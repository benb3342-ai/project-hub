// Templates: choosing one for new work, and keeping the list of them in a project's settings.

import { useState } from "react";
import { type Details, type Template, api } from "./api";
import { type Start, typeOf } from "./choices";
import { useProject } from "./project";
import { TypeIcon } from "./type-icons";
import { ConfirmButton, Dialog, Field, Form, textFrom } from "./ui";
import { WorkDetails, detailsFrom, useSkills } from "./work-details";

/** Chooses what new work starts as: a type or a template. */
export function StartSelect(props: { label: string; starts: Start[]; value: Start; onChoose: (start: Start) => void }) {
  const options = (starts: Start[]) =>
    starts.map((start) => (
      <option key={start.key} value={start.key}>
        {start.name}
      </option>
    ));
  const templates = props.starts.filter((start) => start.template);
  return (
    <select
      aria-label={props.label}
      value={props.value.key}
      onChange={(event) => props.onChoose(props.starts.find((start) => start.key === event.target.value)!)}
    >
      {options(props.starts.filter((start) => !start.template))}
      {templates.length > 0 && <optgroup label="Templates">{options(templates)}</optgroup>}
    </select>
  );
}

export function Templates() {
  const { project, attempt } = useProject();
  const [editing, setEditing] = useState<Template | "new" | null>(null);
  return (
    <section>
      <h2>Templates</h2>
      <p className="muted">
        Start new work with its headings, checklist and other details filled in, such as a bug report or a site visit. Choose a template from the list
        of types when you add work. You can also make one from a work item, under More.
      </p>
      <ul className="settings-list">
        {project.templates.map((template) => (
          <li key={template.id}>
            <TypeIcon {...typeOf(template, project)} />
            <span className="grow">{template.name}</span>
            <button
              aria-label={`Edit ${template.name}`}
              onClick={() => attempt(async () => setEditing(await api<Template>("GET", `/templates/${template.id}`)))}
            >
              Edit
            </button>
            <ConfirmButton
              label="Delete"
              question={`Delete the template ${template.name}? Work that started from it stays as it is. This can't be undone.`}
              onConfirm={() => attempt(() => api("DELETE", `/templates/${template.id}`))}
            />
          </li>
        ))}
      </ul>
      <button onClick={() => setEditing("new")}>New template</button>
      {editing && (
        <TemplateForm id={editing === "new" ? undefined : editing.id} {...(editing === "new" ? { name: "", details: {} } : editing)} onClose={() => setEditing(null)} />
      )}
    </section>
  );
}

/** Changes a template, or makes a new one if there is no `id`. */
export function TemplateForm(props: { id?: number; name: string; details: Details; onClose: () => void }) {
  const { project, refresh } = useProject();
  const skills = useSkills();
  if (!skills) return null;
  return (
    <Dialog title={props.id ? "Edit template" : "New template"} className="details-dialog" onClose={props.onClose}>
      <Form
        submit="Save template"
        onCancel={props.onClose}
        onSubmit={async (data) => {
          const body = { name: textFrom(data, "name"), details: detailsFrom(data, project) };
          await (props.id ? api("PATCH", `/templates/${props.id}`, body) : api("POST", `/projects/${project.id}/templates`, body));
          await refresh();
          props.onClose();
        }}
      >
        <Field label="Template name">
          <input name="name" required maxLength={50} autoFocus defaultValue={props.name} placeholder="Bug report" />
        </Field>
        <WorkDetails details={props.details} skills={skills} isTitleNeeded={false} />
      </Form>
    </Dialog>
  );
}
