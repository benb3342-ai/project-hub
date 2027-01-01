// The part of a form that says what new work starts with, for templates and repeating work.

import { useEffect, useState } from "react";
import { type Details, type FullItem, type ListName, type Named, type OwnField, type Project, api } from "./api";
import { listLinesIn } from "./checklists";
import { assignableTo, typeKey, typesIn } from "./choices";
import { useProject } from "./project";
import { TextBox } from "./text-box";
import { Field, PRIORITY_NAMES, textFrom } from "./ui";

/** Every skill, or null until they arrive. Wait for them before showing `WorkDetails`. */
export function useSkills(): Named[] | null {
  const [skills, setSkills] = useState<Named[] | null>(null);
  useEffect(() => void api<Named[]>("GET", "/skills").then(setSkills, () => setSkills([])), []);
  return skills;
}

/** Shows details to change. Read them back with `detailsFrom`. */
export function WorkDetails({ details, skills, isTitleNeeded }: { details: Details; skills: Named[]; isTitleNeeded: boolean }) {
  const { project } = useProject();
  const types = typesIn(project);
  const [type, setType] = useState(details.type ? typeKey({ type: details.type, work_type_id: details.work_type_id ?? null }) : "story");
  const values = details.field_values ?? {};
  const fields = project.fields.filter((field) => field.shown_on.length === 0 || field.shown_on.includes(type) || field.id in values);
  const firstState = project.states.find((state) => !["done", "cancelled"].includes(state.category));

  return (
    <>
      <Field label={isTitleNeeded ? "Title" : "Title starts with (optional)"}>
        <input name="title" required={isTitleNeeded} maxLength={300} defaultValue={details.title} />
      </Field>
      <div className="properties">
        <Field label="Type">
          <select name="type" value={type} onChange={(event) => setType(event.target.value)}>
            <Options options={types.map(({ key, name }) => ({ id: key, name }))} />
          </select>
        </Field>
        <Field label="Status">
          <select name="state_id" defaultValue={details.state_id ?? firstState?.id}>
            <Options options={project.states} />
          </select>
        </Field>
        <Field label="Assignee">
          <select name="assignee_id" defaultValue={details.assignee_id ?? ""}>
            <Options options={assignableTo(project)} none="Unassigned" />
          </select>
        </Field>
        <Field label="Priority">
          <select name="priority" defaultValue={details.priority ?? "none"}>
            <Options options={Object.entries(PRIORITY_NAMES).map(([id, name]) => ({ id, name }))} />
          </select>
        </Field>
        {project.teams.length > 1 && (
          <Field label="Team">
            <select name="team_id" defaultValue={details.team_id ?? ""}>
              <Options options={project.teams} none="Not set" />
            </select>
          </Field>
        )}
        <Field label="Skill needed">
          <select name="skill_id" defaultValue={details.skill_id ?? ""}>
            <Options options={skills} none="Any" />
          </select>
        </Field>
        <Field label="Points">
          <input name="points" type="number" min="0" step="any" defaultValue={details.points ?? ""} />
        </Field>
        <Field label="Hours">
          <input name="hours" type="number" min="0" step="any" defaultValue={details.hours ?? ""} />
        </Field>
        {fields.map((field) => (
          <Field key={field.id} label={field.name}>
            <OwnInput field={field} value={values[field.id]} />
          </Field>
        ))}
      </div>
      {project.labels.length > 0 && (
        <div className="checks" role="group" aria-label="Labels">
          {project.labels.map((label) => (
            <label key={label.id}>
              <input type="checkbox" name="label_ids" value={label.id} defaultChecked={details.label_ids?.includes(label.id)} />{" "}
              <span className="dot" style={{ background: label.colour }} /> {label.name}
            </label>
          ))}
        </div>
      )}
      <div className="field">
        <span>Description</span>
        <TextBox
          name="description"
          aria-label="Description"
          rows={8}
          defaultValue={details.description}
          placeholder={"## What happened\n\n## Steps to see it"}
        />
      </div>
      <Field label="Acceptance criteria" hint="One on each line. They can be ticked off later.">
        <textarea name="criteria" rows={3} defaultValue={details.criteria?.join("\n")} />
      </Field>
      <Field label="Checklist" hint="One thing to do on each line.">
        <textarea name="checklist" rows={3} defaultValue={details.checklist?.join("\n")} placeholder={"Book parking\nTell the customer"} />
      </Field>
    </>
  );
}

function Options({ options, none }: { options: { id: number | string; name: string }[]; none?: string }) {
  return (
    <>
      {none && <option value="">{none}</option>}
      {options.map((option) => (
        <option key={option.id} value={option.id}>
          {option.name}
        </option>
      ))}
    </>
  );
}

const inputName = (field: OwnField) => `field ${field.id}`;

/** An input for one of the project's own fields. */
function OwnInput({ field, value }: { field: OwnField; value: string | number | boolean | undefined }) {
  const name = inputName(field);
  const text = value === undefined ? "" : String(value);
  switch (field.kind) {
    case "text":
      return <input name={name} maxLength={500} defaultValue={text} />;
    case "number":
      return <input name={name} type="number" step="any" defaultValue={text} />;
    case "date":
      return <input name={name} type="date" defaultValue={text} />;
    case "choice":
      return (
        <select name={name} defaultValue={text}>
          <Options options={field.options} none="None" />
        </select>
      );
    case "checkbox":
      return <input name={name} type="checkbox" defaultChecked={Boolean(value)} />;
  }
}

/** Reads what someone entered in `WorkDetails`. The server ignores what is empty. */
export function detailsFrom(data: FormData, project: Project): Details {
  const number = (name: string) => (textFrom(data, name) === "" ? null : Number(data.get(name)));
  const type = typesIn(project).find((option) => option.key === data.get("type"))!;
  const values = project.fields.flatMap((field) => {
    const text = textFrom(data, inputName(field));
    if (!text) return [];
    const isNumber = field.kind === "number" || field.kind === "choice";
    return [[field.id, field.kind === "checkbox" ? true : isNumber ? Number(text) : text]];
  });
  return {
    title: textFrom(data, "title").trim(),
    description: textFrom(data, "description"),
    type: type.type,
    work_type_id: type.work_type_id,
    priority: textFrom(data, "priority") as Details["priority"],
    state_id: number("state_id"),
    team_id: number("team_id"),
    assignee_id: number("assignee_id"),
    skill_id: number("skill_id"),
    points: number("points"),
    hours: number("hours"),
    label_ids: data.getAll("label_ids").map(Number),
    field_values: Object.fromEntries(values),
    checklist: listLinesIn(textFrom(data, "checklist")),
    criteria: listLinesIn(textFrom(data, "criteria")),
  };
}

/** What other work could take from this item. Its checklists start again, and its pictures stay behind, as they belong to it. */
export function detailsOf(item: FullItem): Details {
  const { title, type, work_type_id, priority, team_id, assignee_id, skill_id, points, hours, label_ids, field_values } = item;
  const description = item.description
    .replace(/!\[[^\]]*\]\(\/api\/attachments\/\d+\/picture\)\n?/g, "")
    .replace(/^(\s*(?:[-*+]|\d+[.)]) )\[x\]/gim, "$1[ ]");
  const linesOf = (list: ListName) => item.checklist_lines.filter((line) => line.list === list).map((line) => line.text);
  const lists = { checklist: linesOf("checklist"), criteria: linesOf("criteria") };
  return { title, type, work_type_id, priority, team_id, assignee_id, skill_id, points, hours, label_ids, field_values, description, ...lists };
}
