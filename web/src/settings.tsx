// Project settings: details, members, board columns, labels and teams.

import { useEffect, useState } from "react";
import { type Category, type Concern, type Named, type Role, api } from "./api";
import { CONCERN_NAMES } from "./cards";
import { OwnFields, WorkTypes } from "./customise";
import { Repositories } from "./git";
import { ColumnLimits } from "./moves";
import { SaveAsTemplate } from "./new-project";
import { useProject } from "./project";
import { PutProjectAway } from "./put-away";
import { Repeats } from "./repeats";
import { Link } from "./router";
import { Rules } from "./rules";
import { PageTemplates } from "./page-templates";
import { Templates } from "./templates";
import { COLOURS } from "./type-icons";
import { ConfirmButton, Field, Form, Rename, linesIn, textFrom } from "./ui";

const CATEGORY_NAMES: Record<Category, string> = {
  backlog: "Backlog",
  todo: "To do",
  in_progress: "In progress",
  done: "Done",
  cancelled: "Cancelled",
};

const ROLE_NAMES: Record<Role, string> = {
  admin: "Admin: can change settings",
  member: "Member: can change work",
  viewer: "Viewer: can only look",
};

function Options({ names }: { names: Record<string, string> }) {
  return Object.entries(names).map(([value, name]) => (
    <option key={value} value={value}>
      {name}
    </option>
  ));
}

export function Settings({ onChanged }: { onChanged: () => Promise<void> }) {
  const { project, isAdmin, canEdit, refresh } = useProject();
  return (
    <div className="page narrow">
      {canEdit && (
        <p>
          <Link href={`/p/${project.key}/settings/bin`}>Bin</Link> <span className="muted">Restore things that were deleted in the last 30 days.</span>
        </p>
      )}
      {!isAdmin && <p className="muted">Only project admins can change most of these settings.</p>}
      <fieldset disabled={!isAdmin}>
        <h2>Details</h2>
        <Form
          submit="Save details"
          onSubmit={async (data) => {
            await api("PATCH", `/projects/${project.id}`, { name: textFrom(data, "name"), description: textFrom(data, "description") });
            await Promise.all([refresh(), onChanged()]);
          }}
        >
          <Field label="Name">
            <input name="name" required maxLength={100} defaultValue={project.name} />
          </Field>
          <Field label="Description">
            <textarea name="description" rows={3} defaultValue={project.description} />
          </Field>
        </Form>
        <WorkingHours />
        <Members />
        <Columns />
        <Rules />
        <CardColours />
        <WorkTypes />
        <OwnFields />
        <Teams />
        <section>
          <h2>Request form</h2>
          <p className="muted">
            Let people outside the project ask it for work. <Link href={`/p/${project.key}/requests/form`}>Set up the form</Link>
          </p>
        </section>
        <SaveAsTemplate />
        <SafePlanning />
        <Repositories />
        <PutProjectAway onChanged={onChanged} />
      </fieldset>
      <fieldset disabled={!canEdit}>
        <Templates />
        <PageTemplates />
        <Repeats />
        <Labels />
      </fieldset>
    </div>
  );
}

const WEEK = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];

function WorkingHours() {
  const { project, refresh } = useProject();
  const total = project.working_hours.reduce((sum, hours) => sum + hours, 0);
  return (
    <section>
      <h2>Working hours</h2>
      <p className="muted">
        The timeline uses these to turn hours into dates, and estimates use them for day rates. They add up to {total} hours a week.
        An administrator can add bank holidays on the Admin page.
      </p>
      <Form
        submit="Save working hours"
        onSubmit={async (data) => {
          await api("PATCH", `/projects/${project.id}`, { working_hours: WEEK.map((day) => Number(data.get(day))) });
          await refresh();
        }}
      >
        <div className="week">
          {WEEK.map((day, index) => (
            <Field key={day} label={day}>
              <input name={day} type="number" min="0" max="24" step="any" required defaultValue={project.working_hours[index]} />
            </Field>
          ))}
        </div>
      </Form>
    </section>
  );
}

function Members() {
  const { project, attempt, refresh } = useProject();
  const [people, setPeople] = useState<Named[]>([]);
  useEffect(() => void api<Named[]>("GET", "/users").then(setPeople, () => {}), []);
  const others = people.filter((person) => !project.members.some((member) => member.id === person.id));
  const setRole = (id: number, role: string) => api("PUT", `/projects/${project.id}/members/${id}`, { role });

  return (
    <section>
      <h2>Members</h2>
      <ul className="settings-list">
        {project.members.map((member) => (
          <li key={member.id}>
            <span className="grow">
              {member.name}
              {!member.is_active && <span className="muted"> (account turned off)</span>}
            </span>
            <select aria-label={`Role for ${member.name}`} value={member.role} onChange={(event) => attempt(() => setRole(member.id, event.target.value))}>
              <Options names={ROLE_NAMES} />
            </select>
            <ConfirmButton
              label="Remove"
              question={`Remove ${member.name} from ${project.name}? Their unfinished work will become unassigned.`}
              onConfirm={() => attempt(() => api("DELETE", `/projects/${project.id}/members/${member.id}`))}
            />
          </li>
        ))}
      </ul>
      {others.length > 0 ? (
        <Form
          className="inline-form"
          submit="Add member"
          onSubmit={async (data) => {
            await setRole(Number(data.get("person")), textFrom(data, "role"));
            await refresh();
          }}
        >
          <select name="person" aria-label="Person to add">
            {others.map((person) => (
              <option key={person.id} value={person.id}>
                {person.name}
              </option>
            ))}
          </select>
          <select name="role" aria-label="Role" defaultValue="member">
            <Options names={ROLE_NAMES} />
          </select>
        </Form>
      ) : (
        <p className="muted">Everyone with an account is in this project. An administrator can add more people.</p>
      )}
    </section>
  );
}

function Columns() {
  const { project, attempt, refresh } = useProject();
  const change = (id: number, changes: object) => attempt(() => api("PATCH", `/states/${id}`, changes));
  return (
    <section>
      <h2>Board columns</h2>
      <p className="muted">
        The category tells charts what a column means, so you can name columns however you like. Set a limit to be
        warned on the board when a column holds too much at once. Limits leave out epics and features, and never stop anyone moving work.
        A definition of done reminds people what must be true before work leaves a column. “Moving work here” can hold work back until things are filled in.
      </p>
      <ul className="settings-list">
        {project.states.map((state, index) => (
          <li key={state.id}>
            <Rename className="grow" what="Column name" value={state.name} onSave={(name) => change(state.id, { name })} />
            <select aria-label={`Category for ${state.name}`} value={state.category} onChange={(event) => change(state.id, { category: event.target.value })}>
              <Options names={CATEGORY_NAMES} />
            </select>
            <input
              key={state.wip_limit}
              type="number"
              className="limit"
              aria-label={`Limit for ${state.name}`}
              placeholder="No limit"
              min="0"
              max="999"
              defaultValue={state.wip_limit ?? ""}
              onBlur={(event) => {
                const { value, validity } = event.target;
                if (!validity.valid) event.target.value = String(state.wip_limit ?? "");
                else if (Number(value) !== (state.wip_limit ?? 0)) change(state.id, { wip_limit: Number(value) });
              }}
            />
            <button aria-label={`Move ${state.name} left`} disabled={index === 0} onClick={() => change(state.id, { position: index - 1 })}>
              ←
            </button>
            <button
              aria-label={`Move ${state.name} right`}
              disabled={index === project.states.length - 1}
              onClick={() => change(state.id, { position: index + 1 })}
            >
              →
            </button>
            <ConfirmButton
              label="Delete"
              question={`Delete the ${state.name} column? It must be empty.`}
              onConfirm={() => attempt(() => api("DELETE", `/states/${state.id}`))}
            />
            <details>
              <summary>Definition of done{state.definition_of_done && ` (${linesIn(state.definition_of_done).length})`}</summary>
              <textarea
                key={state.definition_of_done}
                aria-label={`Definition of done for ${state.name}`}
                placeholder="One thing on each line, such as: Tested by someone else"
                rows={4}
                maxLength={2000}
                defaultValue={state.definition_of_done}
                onBlur={(event) => {
                  const definition_of_done = linesIn(event.target.value).join("\n");
                  if (definition_of_done !== state.definition_of_done) change(state.id, { definition_of_done });
                }}
              />
            </details>
            <ColumnLimits state={state} onChange={(limits) => change(state.id, limits)} />
          </li>
        ))}
      </ul>
      <Form
        className="inline-form"
        submit="Add column"
        clearAfter
        onSubmit={async (data) => {
          await api("POST", `/projects/${project.id}/states`, { name: textFrom(data, "name"), category: textFrom(data, "category") });
          await refresh();
        }}
      >
        <input name="name" required maxLength={50} placeholder="Column name" aria-label="Column name" />
        <select name="category" aria-label="Category" defaultValue="in_progress">
          <Options names={CATEGORY_NAMES} />
        </select>
      </Form>
    </section>
  );
}

function CardColours() {
  const { project, attempt } = useProject();
  const { card_colours } = project;
  return (
    <section>
      <h2>Card colours</h2>
      <p className="muted">
        Pick out unfinished cards on the board that need attention. Blocked means waiting for other work that isn't finished. A card with
        more than one reason takes the first colour in this list.
      </p>
      <div className="card-colours">
        {(Object.keys(CONCERN_NAMES) as Concern[]).map((concern) => (
          <Field key={concern} label={CONCERN_NAMES[concern]}>
            <span className="pair">
              <span className={`swatch ${card_colours[concern] ? `colour-${card_colours[concern]}` : "no-colour"}`} />
              <select
                className="grow"
                value={card_colours[concern] ?? ""}
                onChange={(event) =>
                  attempt(() =>
                    api("PATCH", `/projects/${project.id}`, { card_colours: { [concern]: event.target.value || null } }),
                  )
                }
              >
                <option value="">No colour</option>
                {COLOURS.map((colour) => (
                  <option key={colour} value={colour}>
                    {colour[0]!.toUpperCase() + colour.slice(1)}
                  </option>
                ))}
              </select>
            </span>
          </Field>
        ))}
      </div>
    </section>
  );
}

function Teams() {
  const { project, attempt, refresh } = useProject();
  return (
    <section>
      <h2>Teams</h2>
      <p className="muted">One team is enough for most projects. Add more if groups of people run separate sprints.</p>
      {project.teams.map((team) => {
        const save = (changes: object) => attempt(() => api("PATCH", `/teams/${team.id}`, changes));
        return (
          <div key={team.id} className="team">
            <div className="settings-line">
              <Rename className="grow" what="Team name" value={team.name} onSave={(name) => save({ name })} />
              {project.teams.length > 1 && (
                <ConfirmButton
                  label="Delete"
                  question={`Delete ${team.name}? It must have no work items or sprints.`}
                  onConfirm={() => attempt(() => api("DELETE", `/teams/${team.id}`))}
                />
              )}
            </div>
            <div className="checks">
              {project.members.map((member) => (
                <label key={member.id}>
                  <input
                    type="checkbox"
                    checked={team.member_ids.includes(member.id)}
                    onChange={(event) =>
                      save({
                        member_ids: event.target.checked
                          ? [...team.member_ids, member.id]
                          : team.member_ids.filter((id) => id !== member.id),
                      })
                    }
                  />{" "}
                  {member.name}
                </label>
              ))}
            </div>
          </div>
        );
      })}
      <Form
        className="inline-form"
        submit="Add team"
        clearAfter
        onSubmit={async (data) => {
          await api("POST", `/projects/${project.id}/teams`, { name: textFrom(data, "name") });
          await refresh();
        }}
      >
        <input name="name" required maxLength={50} placeholder="Team name" aria-label="Team name" />
      </Form>
    </section>
  );
}

function SafePlanning() {
  const { project, attempt } = useProject();
  return (
    <section>
      <h2>SAFe planning</h2>
      <p className="muted">
        For several teams that plan together. It adds a Planning tab, with Planning Intervals, team objectives, a board of what each team
        needs from the others, and a way to rank features. Turning it off hides the tab and keeps the plans.
      </p>
      <label className="check">
        <input
          type="checkbox"
          checked={project.is_safe_on}
          onChange={(event) => attempt(() => api("PATCH", `/projects/${project.id}`, { is_safe_on: event.target.checked }))}
        />{" "}
        Use SAFe planning in this project
      </label>
    </section>
  );
}

function Labels() {
  const { project, attempt, refresh, isAdmin } = useProject();
  return (
    <section>
      <h2>Labels</h2>
      <ul className="settings-list">
        {project.labels.map((label) => {
          const save = (changes: object) =>
            attempt(() => api("PATCH", `/labels/${label.id}`, { name: label.name, colour: label.colour, ...changes }));
          return (
            <li key={label.id}>
              <input
                key={label.colour}
                type="color"
                aria-label={`Colour for ${label.name}`}
                defaultValue={label.colour}
                onBlur={(event) => event.target.value !== label.colour && save({ colour: event.target.value })}
              />
              <Rename className="grow" what="Label name" value={label.name} onSave={(name) => save({ name })} />
              {isAdmin && (
                <ConfirmButton
                  label="Delete"
                  question={`Delete the label ${label.name}? It will be taken off every work item.`}
                  onConfirm={() => attempt(() => api("DELETE", `/labels/${label.id}`))}
                />
              )}
            </li>
          );
        })}
      </ul>
      <Form
        className="inline-form"
        submit="Add label"
        clearAfter
        onSubmit={async (data) => {
          await api("POST", `/projects/${project.id}/labels`, { name: textFrom(data, "name"), colour: textFrom(data, "colour") });
          await refresh();
        }}
      >
        <input name="colour" type="color" aria-label="Colour" defaultValue="#3a7bd5" />
        <input name="name" required maxLength={50} placeholder="Label name" aria-label="Label name" />
      </Form>
    </section>
  );
}
