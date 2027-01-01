// Starting a project, from nothing or from a template, and saving a project as a template for others.

import { useEffect, useState } from "react";
import { type ProjectTemplate, api } from "./api";
import { useProject } from "./project";
import { navigate } from "./router";
import { ConfirmButton, Dialog, Field, Form, count, textFrom, today } from "./ui";

export function NewProject({ onClose, onCreated }: { onClose: () => void; onCreated: () => Promise<void> }) {
  const [key, setKey] = useState("");
  const [keyEdited, setKeyEdited] = useState(false);
  const [templates, setTemplates] = useState<ProjectTemplate[]>([]);
  const [chosen, setChosen] = useState("");
  const template = templates.find((option) => option.id === chosen);
  const load = async () => setTemplates(await api("GET", "/project-templates"));
  // Without the list, people can still start from nothing.
  useEffect(() => void load().catch(() => {}), []);

  /** Suggests initials for several words ("Office Move" gives OM), or the first letters of one. */
  function suggestKey(name: string) {
    if (keyEdited) return;
    const words = name.toUpperCase().replace(/[^A-Z0-9 ]/g, "").split(" ").filter(Boolean);
    setKey(words.length > 1 ? words.map((word) => word[0]).join("").slice(0, 10) : (words[0] ?? "").slice(0, 4));
  }

  async function create(data: FormData) {
    const project = await api<{ key: string }>("POST", "/projects", {
      name: textFrom(data, "name"),
      key,
      description: textFrom(data, "description"),
      ...(template && { template: template.id, starts_on: textFrom(data, "starts_on") || null }),
    });
    await onCreated();
    onClose();
    navigate(`/p/${project.key}/${template ? "board" : "backlog"}`);
  }

  return (
    <Dialog title="New project" onClose={onClose}>
      <Form submit="Create project" onSubmit={create} onCancel={onClose}>
        <Field label="Name">
          <input name="name" required maxLength={100} autoFocus onChange={(event) => suggestKey(event.target.value)} />
        </Field>
        <Field label="Key" hint={`Starts every work item's number, such as ${key || "WEB"}-1. It can't be changed later.`}>
          <input
            required
            minLength={2}
            maxLength={10}
            value={key}
            onChange={(event) => {
              setKey(event.target.value.toUpperCase());
              setKeyEdited(true);
            }}
          />
        </Field>
        <Field label="Description (optional)">
          <textarea name="description" rows={3} />
        </Field>
        {templates.length > 0 && (
          <Field label="Start from">
            <select value={chosen} onChange={(event) => setChosen(event.target.value)}>
              <option value="">An empty project with the usual columns</option>
              {templates.map((option) => (
                <option key={option.id} value={option.id}>
                  {option.name}
                </option>
              ))}
            </select>
          </Field>
        )}
        {template && (
          <div className="template-summary">
            {template.description && <p>{template.description}</p>}
            <p className="muted">
              Columns: {template.columns.join(", ")}.
              {(template.work > 0 || template.pages > 0) &&
                ` Comes with ${[template.work > 0 && count(template.work, "work item"), template.pages > 0 && count(template.pages, "page")].filter(Boolean).join(" and ")}.`}
              {template.created_by_name && ` Saved by ${template.created_by_name}.`}
            </p>
            {template.can_delete && (
              <ConfirmButton
                label="Delete this template"
                question={`Delete the template ${template.name}? Projects that started from it stay as they are. This can't be undone.`}
                onConfirm={async () => {
                  await api("DELETE", `/project-templates/${template.id}`);
                  setChosen("");
                  await load();
                }}
              />
            )}
          </div>
        )}
        {template?.has_dates && (
          <Field label="The project starts on" hint="The template's dates are counted from this day.">
            <input name="starts_on" type="date" required defaultValue={today()} />
          </Field>
        )}
      </Form>
    </Dialog>
  );
}

/** Saves this project as a template. Shown in its settings. */
export function SaveAsTemplate() {
  const { project } = useProject();
  const [isOpen, setOpen] = useState(false);
  const [saved, setSaved] = useState<string | null>(null);
  return (
    <section>
      <h2>Use this project as a template</h2>
      <p className="muted">
        Anyone can then start a project with the same columns, labels, types, fields, rules and templates, and its pages and work if you like.
      </p>
      <button onClick={() => setOpen(true)}>Save as a template</button>
      <p role="status">{saved && `${saved} is ready. Choose it under “Start from” when you make a project.`}</p>
      {isOpen && (
        <Dialog title="Save as a template" onClose={() => setOpen(false)}>
          <Form
            submit="Save template"
            onCancel={() => setOpen(false)}
            onSubmit={async (data) => {
              const name = textFrom(data, "name");
              await api("POST", `/projects/${project.id}/save-as-template`, {
                name,
                description: textFrom(data, "description"),
                with_work: data.has("with_work"),
                with_pages: data.has("with_pages"),
              });
              setSaved(name);
              setOpen(false);
            }}
          >
            <Field label="Template name">
              <input name="name" required maxLength={100} autoFocus defaultValue={project.name} />
            </Field>
            <Field label="Description (optional)">
              <textarea name="description" rows={2} maxLength={500} />
            </Field>
            <label className="check">
              <input type="checkbox" name="with_work" /> Keep the work items, as if none had been started
            </label>
            <label className="check">
              <input type="checkbox" name="with_pages" defaultChecked /> Keep the wiki pages
            </label>
            <p className="muted">
              Everyone with an account will be able to read what the template holds, even if they aren't in this project. People, comments, estimates and files are left out.
            </p>
          </Form>
        </Dialog>
      )}
    </section>
  );
}
