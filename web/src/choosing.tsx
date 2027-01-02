// Ticking several work items in the backlog or table, and changing them together.

import { type ReactNode, useRef, useState } from "react";
import { type Item, type ItemChanges, type Named, type OwnField, type Priority, api } from "./api";
import { assignableTo, parentsFor, sprintsFor, typeChanges, typesIn } from "./choices";
import { milestonesFor, releasesFor } from "./milestones";
import { useProject } from "./project";
import { Dialog, Field, Form, PRIORITY_NAMES, textFrom } from "./ui";

/** Called when a box is ticked or cleared. `toHere` does the same to everything since the last one. */
type Choose = (item: Item, isChosen: boolean, toHere: boolean) => void;

/**
 * Keeps track of what is ticked. `listed` is every work item on show, in order.
 * Work that a filter hides stops counting as ticked, so nobody changes what they can't see.
 */
export function useChosen(listed: Item[], skills: Named[]) {
  const [ids, setIds] = useState<ReadonlySet<number>>(new Set());
  const [changing, setChanging] = useState(false);
  const last = useRef<number | null>(null);
  const items = listed.filter((item) => ids.has(item.id));
  const chosen: ReadonlySet<number> = new Set(items.map((item) => item.id));

  const choose: Choose = (item, isChosen, toHere) => {
    const here = listed.indexOf(item);
    const from = toHere ? listed.findIndex((other) => other.id === last.current) : -1;
    const range = from < 0 ? [item] : listed.slice(Math.min(from, here), Math.max(from, here) + 1);
    const next = new Set(chosen);
    for (const { id } of range) {
      if (isChosen) next.add(id);
      else next.delete(id);
    }
    last.current = item.id;
    setIds(next);
  };
  const clear = () => setIds(new Set());

  const chosenBar: ReactNode = items.length > 0 && (
    <div className="chosen-bar" role="region" aria-label="Ticked work items">
      <strong role="status">{items.length} ticked</strong>
      <button className="primary" onClick={() => setChanging(true)}>
        Change {items.length === 1 ? "it" : "them"}
      </button>
      <button className="quiet" onClick={clear}>
        Clear ticks
      </button>
      {changing && <ChangeForm items={items} skills={skills} onClose={() => setChanging(false)} onChanged={clear} />}
    </div>
  );
  return { chosen, choose, chooseAll: (all: boolean) => setIds(new Set(all ? listed.map((item) => item.id) : [])), chosenBar };
}

export function Tick({ item, isChosen, choose }: { item: Item; isChosen: boolean; choose: Choose }) {
  return (
    <label className="tick" title="Hold Shift to tick everything in between">
      <input
        type="checkbox"
        aria-label={`Tick ${item.key}`}
        checked={isChosen}
        onChange={(event) => choose(item, event.target.checked, (event.nativeEvent as MouseEvent).shiftKey)}
      />
    </label>
  );
}

const KEEP = "keep";
const NONE = "none";

function ChangeForm({ items, skills, onClose, onChanged }: { items: Item[]; skills: Named[]; onClose: () => void; onChanged: () => void }) {
  const { project, items: everything, attempt } = useProject();
  const [sprint, setSprint] = useState(KEEP);
  const [adding, setAdding] = useState<number[]>([]);
  const [removing, setRemoving] = useState<number[]>([]);
  const parents = parentsFor(everything, items);
  const types = typesIn(project);
  const hasSprint = sprint !== KEEP && sprint !== NONE;

  async function save(data: FormData) {
    const changes: ItemChanges = {};
    const id = (name: "state_id" | "assignee_id" | "team_id" | "sprint_id" | "milestone_id" | "release_id" | "module_id" | "parent_id" | "skill_id") => {
      const choice = data.get(name);
      // A choice that isn't on the form, or is switched off, is left alone.
      if (choice !== null && choice !== KEEP) Object.assign(changes, { [name]: choice === NONE ? null : Number(choice) });
    };
    for (const name of ["state_id", "assignee_id", "team_id", "sprint_id", "milestone_id", "release_id", "module_id", "parent_id", "skill_id"] as const) id(name);
    const priority = textFrom(data, "priority");
    if (priority !== KEEP) changes.priority = priority as Priority;
    const type = types.find((option) => option.key === data.get("type"));
    if (type) Object.assign(changes, typeChanges(type));
    for (const field of project.fields) {
      const choice = data.get(`field:${field.id}`);
      if (choice === KEEP) continue;
      const typed = textFrom(data, `field:${field.id} value`);
      const chosen = { text: typed, number: Number(typed), date: typed, choice: Number(choice), checkbox: true }[field.kind];
      changes.field_values = { ...changes.field_values, [field.id]: choice === NONE ? null : chosen };
    }
    for (const name of ["start_date", "due_date"] as const) {
      const choice = data.get(name);
      if (choice !== KEEP) changes[name] = choice === NONE ? null : textFrom(data, `${name} day`);
    }
    if (Object.keys(changes).length + adding.length + removing.length === 0) throw new Error("Choose something to change.");
    await api("POST", `/projects/${project.id}/items/change`, {
      item_ids: items.map((item) => item.id),
      changes,
      add_label_ids: adding,
      remove_label_ids: removing,
    });
    onClose();
    onChanged();
    // Reloads the project, and clears any problem left from an earlier change.
    await attempt(async () => {});
  }

  const labels = (title: string, ids: number[], set: (ids: number[]) => void, others: number[], setOthers: (ids: number[]) => void) => (
    <div className="label-choices" role="group" aria-label={title}>
      <span className="muted">{title}</span>
      {project.labels.map((label) => (
        <button
          key={label.id}
          type="button"
          className="label"
          aria-pressed={ids.includes(label.id)}
          onClick={() => {
            set(ids.includes(label.id) ? ids.filter((id) => id !== label.id) : [...ids, label.id]);
            setOthers(others.filter((id) => id !== label.id));
          }}
        >
          <span className="dot" style={{ background: label.colour }} /> {label.name}
        </button>
      ))}
    </div>
  );

  return (
    <Dialog title={`Change ${items.length} ${items.length === 1 ? "work item" : "work items"}`} className="change-dialog" onClose={onClose}>
      <Form submit={`Change ${items.length}`} onCancel={onClose} onSubmit={save}>
        <div className="properties">
          <Pick label="Status" name="state_id" options={project.states} />
          <Pick label="Assignee" name="assignee_id" none="Unassigned" options={assignableTo(project)} />
          <Field label="Type">
            <select name="type">
              <option value={KEEP}>Leave as it is</option>
              {types.map((type) => (
                <option key={type.key} value={type.key}>
                  {type.name}
                </option>
              ))}
            </select>
          </Field>
          <Field label="Priority">
            <select name="priority">
              <option value={KEEP}>Leave as it is</option>
              {Object.entries(PRIORITY_NAMES).map(([value, name]) => (
                <option key={value} value={value}>
                  {name}
                </option>
              ))}
            </select>
          </Field>
          <Pick label="Sprint" name="sprint_id" none="Backlog" options={sprintsFor(project)} onChoose={setSprint} />
          {project.milestones.length > 0 && <Pick label="Milestone" name="milestone_id" none="None" options={milestonesFor(project.milestones)} />}
          {project.releases.length > 0 && <Pick label="Release" name="release_id" none="None" options={releasesFor(project.releases)} />}
          {project.modules.length > 0 && <Pick label="Module" name="module_id" none="None" options={project.modules} />}
          {project.teams.length > 1 && (
            // A sprint belongs to one team, so choosing a sprint settles this.
            <Pick label="Team" name="team_id" options={project.teams} disabled={hasSprint} hint={hasSprint ? "Goes with the sprint" : undefined} />
          )}
          <Pick label="Parent" name="parent_id" none="None" options={parents} />
          {skills.length > 0 && <Pick label="Skill needed" name="skill_id" none="Any" options={skills} />}
          <DayChoice label="Starts" name="start_date" />
          <DayChoice label="Due" name="due_date" />
          {project.fields.map((field) => (
            <OwnChoice key={field.id} field={field} />
          ))}
        </div>
        {project.labels.length > 0 && (
          <div>
            {labels("Add labels", adding, setAdding, removing, setRemoving)}
            {labels("Remove labels", removing, setRemoving, adding, setAdding)}
          </div>
        )}
      </Form>
    </Dialog>
  );
}

function Pick(props: { label: string; name: string; options: Named[]; none?: string; hint?: string; disabled?: boolean; onChoose?: (value: string) => void }) {
  return (
    <Field label={props.label} hint={props.hint}>
      <select name={props.name} disabled={props.disabled} onChange={(event) => props.onChoose?.(event.target.value)}>
        <option value={KEEP}>Leave as it is</option>
        {props.none && <option value={NONE}>{props.none}</option>}
        {props.options.map((option) => (
          <option key={option.id} value={option.id}>
            {option.name}
          </option>
        ))}
      </select>
    </Field>
  );
}

function DayChoice({ label, name }: { label: string; name: string }) {
  const [choice, setChoice] = useState(KEEP);
  return (
    <div className="field">
      <Field label={label}>
        <select name={name} value={choice} onChange={(event) => setChoice(event.target.value)}>
          <option value={KEEP}>Leave as it is</option>
          <option value={NONE}>No date</option>
          <option value="day">Choose a date</option>
        </select>
      </Field>
      {choice === "day" && <input type="date" name={`${name} day`} aria-label={`${label} on`} required autoFocus />}
    </div>
  );
}

/** One of the project's own fields. What is typed goes in a second control, so that it can be left alone. */
function OwnChoice({ field }: { field: OwnField }) {
  const [choice, setChoice] = useState(KEEP);
  const name = `field:${field.id}`;
  if (field.kind === "choice") return <Pick label={field.name} name={name} none="None" options={field.options} />;
  return (
    <div className="field">
      <Field label={field.name}>
        <select name={name} value={choice} onChange={(event) => setChoice(event.target.value)}>
          <option value={KEEP}>Leave as it is</option>
          <option value={NONE}>{field.kind === "checkbox" ? "Not ticked" : "Empty it"}</option>
          <option value="set">{field.kind === "checkbox" ? "Ticked" : "Change it to"}</option>
        </select>
      </Field>
      {choice === "set" && field.kind !== "checkbox" && (
        <input type={field.kind} name={`${name} value`} aria-label={`New ${field.name}`} step="any" maxLength={500} required autoFocus />
      )}
    </div>
  );
}
