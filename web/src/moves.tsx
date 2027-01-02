// Limits on moving work between columns: where it can come from, who can move it, and what must be filled in first.

import type { Project, State } from "./api";
import { assignableTo } from "./choices";
import { useProject } from "./project";

/** What a column can ask for, apart from the project's own fields. moves.rs on the server has the same list. */
const NEEDS = {
  description: "Description",
  assignee: "Assignee",
  points: "Points",
  hours: "Estimated hours",
  start_date: "Start date",
  due_date: "Due date",
  sprint: "Sprint",
  milestone: "Milestone",
  release: "Release",
  module: "Module",
  parent: "Parent",
  labels: "A label",
  checklist: "Checklist ticked off",
  criteria: "Acceptance criteria met",
  children: "Everything inside finished",
};

export type Limits = Pick<State, "comes_from" | "movers" | "needs">;

/** Whether work can go from one column to another, as far as that column and the person are concerned. */
export function canMove(from: number, to: State, { role }: Project, personId: number): boolean {
  const isRoute = from === to.id || to.comes_from === null || to.comes_from.includes(from);
  return isRoute && (role === "admin" || to.movers === null || to.movers.includes(personId));
}

function Ticks<T>(props: { label: string; options: { value: T; name: string }[]; chosen: T[]; onChange: (chosen: T[]) => void }) {
  const { options, chosen } = props;
  return (
    <div className="checks" role="group" aria-label={props.label}>
      {options.map(({ value, name }) => (
        <label key={String(value)}>
          <input
            type="checkbox"
            checked={chosen.includes(value)}
            onChange={(event) => props.onChange(event.target.checked ? [...chosen, value] : chosen.filter((other) => other !== value))}
          />{" "}
          {name}
        </label>
      ))}
    </div>
  );
}

/** Chooses a column's limits. */
export function ColumnLimits({ state, onChange }: { state: State; onChange: (limits: Partial<Limits>) => void }) {
  const { project } = useProject();
  const { comes_from, movers, needs } = state;
  const others = project.states.filter((other) => other.id !== state.id);
  const people = assignableTo(project);
  const count = [comes_from, movers, needs.length > 0 || null].filter((limit) => limit !== null).length;
  const needOptions = [
    ...Object.entries(NEEDS).map(([value, name]) => ({ value, name })),
    ...project.fields.map((field) => ({ value: `field:${field.id}`, name: field.name })),
  ];
  return (
    <details className="column-limits">
      <summary>Moving work here{count > 0 && ` (${count} ${count === 1 ? "limit" : "limits"})`}</summary>
      <label>
        Work can come from{" "}
        <select
          aria-label={`Where work can come from to ${state.name}`}
          value={comes_from ? "some" : "any"}
          onChange={(event) => onChange({ comes_from: event.target.value === "any" ? null : others.map((other) => other.id) })}
        >
          <option value="any">any column</option>
          <option value="some">only these columns</option>
        </select>
      </label>
      {comes_from && (
        <Ticks
          label={`Columns that work can come from to ${state.name}`}
          options={others.map((other) => ({ value: other.id, name: other.name }))}
          chosen={comes_from}
          onChange={(chosen) => onChange({ comes_from: chosen })}
        />
      )}
      <label>
        It can be moved here by{" "}
        <select
          aria-label={`Who can move work to ${state.name}`}
          value={movers ? "some" : "any"}
          onChange={(event) => onChange({ movers: event.target.value === "any" ? null : [] })}
        >
          <option value="any">anyone who can change work</option>
          <option value="some">project admins and these people</option>
        </select>
      </label>
      {movers && (
        <Ticks
          label={`People who can move work to ${state.name}`}
          options={people.filter((person) => person.role !== "admin").map((person) => ({ value: person.id, name: person.name }))}
          // Leave out anyone who has gone, or the server would refuse the list.
          chosen={movers.filter((id) => people.some((person) => person.id === id))}
          onChange={(chosen) => onChange({ movers: chosen })}
        />
      )}
      <span>Fill in these first</span>
      <Ticks
        label={`What to fill in before work moves to ${state.name}`}
        options={needOptions}
        chosen={needs.filter((need) => needOptions.some((option) => option.value === need))}
        onChange={(chosen) => onChange({ needs: chosen })}
      />
    </details>
  );
}
