// Rules: changes that Project Hub makes by itself when something happens, set up in a project's settings.

import { useCallback, useEffect, useState } from "react";
import { type Priority, type Project, type Rule, type RuleEvent, api } from "./api";
import { assignableTo, typesIn } from "./choices";
import { useProject } from "./project";
import { ConfirmButton, Dialog, Field, Form, PRIORITY_NAMES, Problem, formatDate, localDay, textFrom } from "./ui";

const EVENT_NAMES: Record<RuleEvent, string> = {
  finished_inside: "everything inside it is finished",
  started_inside: "something inside it is started",
  moved: "it moves to a column",
  created: "it is added",
};

type NewRule = Omit<Rule, "id" | "is_paused" | "last_used">;

/** Rules that suit most projects, ready to check and save. */
function suggestions({ states }: Project): NewRule[] {
  const first = (category: string) => states.find((state) => state.category === category)?.id;
  const [done, doing] = [first("done"), first("in_progress")];
  const base = { state_id: null, type: null };
  return [
    ...(done ? [{ ...base, name: "Finish work when everything inside it is finished", event: "finished_inside" as const, changes: { state_id: done } }] : []),
    ...(doing ? [{ ...base, name: "Start work when something inside it starts", event: "started_inside" as const, changes: { state_id: doing } }] : []),
  ];
}

/** Says what a rule does, such as "When a Bug is added, set the priority to High." */
function describe(rule: NewRule, project: Project): string {
  const named = (list: { id: number; name: string }[], id: number | null | undefined) => list.find((one) => one.id === id)?.name ?? "something that has gone";
  const what = rule.type ? `a ${typesIn(project).find((type) => type.key === rule.type)?.name ?? "type that has gone"}` : "any work";
  const when = {
    created: `${what} is added`,
    moved: `${what} moves to ${named(project.states, rule.state_id)}`,
    started_inside: `something inside ${what} is started`,
    finished_inside: `everything inside ${what} is finished`,
  }[rule.event];
  const { state_id, assignee_id, priority, label_id } = rule.changes;
  const does = [
    state_id && `move it to ${named(project.states, state_id)}`,
    assignee_id && `assign it to ${named(project.members, assignee_id)}`,
    priority && `set its priority to ${PRIORITY_NAMES[priority]}`,
    label_id && `add the label ${named(project.labels, label_id)}`,
  ].filter(Boolean);
  return `When ${when}, ${does.length > 1 ? `${does.slice(0, -1).join(", ")} and ${does.at(-1)}` : does[0]}.`;
}

export function Rules() {
  const { project, attempt } = useProject();
  const [rules, setRules] = useState<Rule[] | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [editing, setEditing] = useState<Rule | NewRule | null>(null);
  const reload = useCallback(async () => setRules(await api("GET", `/projects/${project.id}/rules`)), [project.id]);
  useEffect(() => void reload().catch(() => setProblem("The list of rules couldn't be loaded. Reload the page to try again.")), [reload]);
  const change = (action: () => Promise<unknown>) => attempt(async () => void (await action(), await reload()));
  const unused = suggestions(project).filter((one) => !rules?.some((rule) => rule.event === one.event));

  return (
    <section>
      <h2>Rules</h2>
      <p className="muted">
        When something happens to a work item, a rule can change it for you. The item's history says which rule it was. Rules aren't held back by
        limits on moving work between columns.
      </p>
      <Problem message={problem} />
      <ul className="settings-list">
        {rules?.map((rule) => (
          <li key={rule.id}>
            <span className="grow">
              {rule.name}
              <br />
              <small className="muted">
                {describe(rule, project)} {rule.is_paused ? "Paused." : rule.last_used ? `Last used on ${formatDate(localDay(new Date(rule.last_used)))}.` : "Not used yet."}
              </small>
            </span>
            <button aria-label={`Edit ${rule.name}`} onClick={() => setEditing(rule)}>
              Edit
            </button>
            <button
              aria-label={`${rule.is_paused ? "Resume" : "Pause"} ${rule.name}`}
              onClick={() => change(() => api("PATCH", `/rules/${rule.id}`, { is_paused: !rule.is_paused }))}
            >
              {rule.is_paused ? "Resume" : "Pause"}
            </button>
            <ConfirmButton
              label="Delete"
              question={`Delete the rule “${rule.name}”? What it has already changed stays. This can't be undone.`}
              onConfirm={() => change(() => api("DELETE", `/rules/${rule.id}`))}
            />
          </li>
        ))}
      </ul>
      <div className="pair">
        <button onClick={() => setEditing({ name: "", event: "moved", state_id: project.states[0]!.id, type: null, changes: {} })}>New rule</button>
        {rules && unused.map((one) => (
          <button key={one.event} className="quiet" onClick={() => setEditing(one)}>
            + {one.name}
          </button>
        ))}
      </div>
      {editing && <RuleForm rule={editing} onSaved={reload} onClose={() => setEditing(null)} />}
    </section>
  );
}

function RuleForm({ rule, onSaved, onClose }: { rule: Rule | NewRule; onSaved: () => Promise<unknown>; onClose: () => void }) {
  const { project } = useProject();
  const [event, setEvent] = useState(rule.event);
  const id = "id" in rule ? rule.id : null;
  const { changes } = rule;
  const pick = (label: string, name: string, chosen: number | undefined, options: { id: number; name: string }[]) => (
    <Field label={label}>
      <select name={name} defaultValue={chosen ?? ""}>
        <option value="">Leave as it is</option>
        {options.map((option) => (
          <option key={option.id} value={option.id}>
            {option.name}
          </option>
        ))}
      </select>
    </Field>
  );
  return (
    <Dialog title={id ? "Edit rule" : "New rule"} onClose={onClose}>
      <Form
        submit="Save rule"
        onCancel={onClose}
        onSubmit={async (data) => {
          const number = (name: string) => Number(data.get(name)) || null;
          const body: object = {
            name: textFrom(data, "name"),
            event,
            state_id: number("state_id"),
            type: textFrom(data, "type") || null,
            changes: {
              state_id: number("to_state"),
              assignee_id: number("to_person"),
              priority: (textFrom(data, "to_priority") || null) as Priority | null,
              label_id: number("to_label"),
            },
          };
          await (id ? api("PUT", `/rules/${id}`, body) : api("POST", `/projects/${project.id}/rules`, body));
          await onSaved();
          onClose();
        }}
      >
        <Field label="Name">
          <input name="name" required maxLength={100} autoFocus defaultValue={rule.name} placeholder="Give new bugs to Sam" />
        </Field>
        <fieldset>
          <legend>When this happens</legend>
          <Field label="For">
            <select name="type" defaultValue={rule.type ?? ""}>
              <option value="">Any work</option>
              {typesIn(project).map((type) => (
                <option key={type.key} value={type.key}>
                  {type.name}
                </option>
              ))}
            </select>
          </Field>
          <Field label="When">
            <select value={event} onChange={(change) => setEvent(change.target.value as RuleEvent)}>
              {Object.entries(EVENT_NAMES).map(([value, name]) => (
                <option key={value} value={value}>
                  {name}
                </option>
              ))}
            </select>
          </Field>
          {event === "moved" && (
            <Field label="Column">
              <select name="state_id" defaultValue={rule.state_id ?? project.states[0]!.id}>
                {project.states.map((state) => (
                  <option key={state.id} value={state.id}>
                    {state.name}
                  </option>
                ))}
              </select>
            </Field>
          )}
        </fieldset>
        <fieldset>
          <legend>Do this</legend>
          {pick("Move it to", "to_state", changes.state_id, project.states)}
          {pick("Assign it to", "to_person", changes.assignee_id, assignableTo(project))}
          <Field label="Set its priority to">
            <select name="to_priority" defaultValue={changes.priority ?? ""}>
              <option value="">Leave as it is</option>
              {Object.entries(PRIORITY_NAMES).map(([value, name]) => (
                <option key={value} value={value}>
                  {name}
                </option>
              ))}
            </select>
          </Field>
          {project.labels.length > 0 && pick("Add the label", "to_label", changes.label_id, project.labels)}
        </fieldset>
      </Form>
    </Dialog>
  );
}
