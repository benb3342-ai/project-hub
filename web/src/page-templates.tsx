// Templates for wiki pages: a few that every project has, and the project's own.

import { useCallback, useEffect, useState } from "react";
import { type Named, api, messageOf } from "./api";
import { useProject } from "./project";
import { ConfirmButton, Dialog, Field, Form, Problem, formatDate, textFrom, today } from "./ui";

interface PageTemplate extends Named {
  body: string;
}

const MEETING = `**Date:** {date}
**People:**

## Agenda

1.

## Notes

-

## Decisions

-

## Actions

- [ ] What, who and by when`;

const DECISION = `**Status:** Proposed
**Date:** {date}
**Decided by:**

## The question

What needs deciding, and why now?

## Options

| Option | For | Against |
| --- | --- | --- |
|  |  |  |
|  |  |  |

## Decision

What we chose, and why.

## What follows from it

-`;

const RUNBOOK = `**Used for:**
**Last checked:** {date}
**Who to ask:**

## Before you start

- [ ] Access you need
- [ ] People to tell

## Steps

1.

## Check that it worked

-

## If it goes wrong

How to undo it, and who to call.`;

const DESIGN = `**Status:** Draft
**Date:** {date}

## What it is for

The problem, and who has it.

## What it must do

-

## How it will work



## Other ways we looked at

-

## Risks and questions

-`;

const HOW_TO = `What this helps you do, in a sentence.

## What you need

-

## Steps

1.

## Common problems

| What you see | What to do |
| --- | --- |
|  |  |`;

const SITE_VISIT = `**Site:**
**Date:** {date}
**Contact on site:**

## Getting there and getting in



## What we looked at

-

## What we found

-

## What to do next

- [ ] What, who and by when`;

const BUILT_IN: Record<string, string> = {
  "Meeting notes": MEETING,
  "Decision record": DECISION,
  Runbook: RUNBOOK,
  Design: DESIGN,
  "How-to guide": HOW_TO,
  "Site visit": SITE_VISIT,
};

/** What a new page starts with. Templates can say {date} where today's date belongs. */
const fillIn = (body: string) => body.replaceAll("{date}", formatDate(today()));

export function usePageTemplates() {
  const { project } = useProject();
  const [templates, setTemplates] = useState<PageTemplate[]>([]);
  const [problem, setProblem] = useState<string | null>(null);
  const reload = useCallback(async () => {
    try {
      setTemplates(await api("GET", `/projects/${project.id}/page-templates`));
      setProblem(null);
    } catch (cause) {
      setProblem(messageOf(cause));
    }
  }, [project.id]);
  useEffect(() => void reload(), [reload]);
  return { templates, problem, reload };
}

/** Chooses what a new page starts with. Its form field is called "body". */
export function PageStart() {
  const { templates, problem } = usePageTemplates();
  return (
    <>
      <Field label="Start with">
        <select name="body" defaultValue="">
          <option value="">An empty page</option>
          {Object.entries(BUILT_IN).map(([name, body]) => (
            <option key={name} value={fillIn(body)}>
              {name}
            </option>
          ))}
          {templates.length > 0 && (
            <optgroup label="This project's templates">
              {templates.map((template) => (
                <option key={template.id} value={fillIn(template.body)}>
                  {template.name}
                </option>
              ))}
            </optgroup>
          )}
        </select>
      </Field>
      <Problem message={problem} />
    </>
  );
}

/** The project's own page templates, in its settings. */
export function PageTemplates() {
  const { templates, problem, reload } = usePageTemplates();
  const [editing, setEditing] = useState<PageTemplate | "new" | null>(null);
  return (
    <section aria-label="Page templates">
      <h2>Page templates</h2>
      <p className="muted">
        Start wiki pages with their headings filled in. {new Intl.ListFormat("en-GB").format(Object.keys(BUILT_IN))} are always there. Add your own here, or
        open a page and choose Save as template.
      </p>
      <Problem message={problem} />
      <ul className="settings-list">
        {templates.map((template) => (
          <li key={template.id}>
            <span className="grow">{template.name}</span>
            <button aria-label={`Edit ${template.name}`} onClick={() => setEditing(template)}>
              Edit
            </button>
            <ConfirmButton
              label="Delete"
              question={`Delete the page template ${template.name}? Pages that started from it stay as they are. This can't be undone.`}
              onConfirm={async () => {
                await api("DELETE", `/page-templates/${template.id}`);
                await reload();
              }}
            />
          </li>
        ))}
      </ul>
      <button onClick={() => setEditing("new")}>New page template</button>
      {editing && <PageTemplateForm {...(editing === "new" ? { name: "", body: "" } : editing)} onSaved={reload} onClose={() => setEditing(null)} />}
    </section>
  );
}

/** Changes a page template, or makes a new one if there is no `id`. */
export function PageTemplateForm(props: { id?: number; name: string; body: string; onSaved?: () => Promise<void>; onClose: () => void }) {
  const { project } = useProject();
  return (
    <Dialog title={props.id ? "Edit page template" : "New page template"} className="details-dialog" onClose={props.onClose}>
      <Form
        submit="Save template"
        onCancel={props.onClose}
        onSubmit={async (data) => {
          const template = { name: textFrom(data, "name"), body: textFrom(data, "body") };
          await (props.id ? api("PATCH", `/page-templates/${props.id}`, template) : api("POST", `/projects/${project.id}/page-templates`, template));
          await props.onSaved?.();
          props.onClose();
        }}
      >
        <Field label="Template name">
          <input name="name" required maxLength={50} autoFocus defaultValue={props.name} placeholder="Site survey" />
        </Field>
        <Field label="What the page starts with" hint="Write {date} where the day's date belongs.">
          <textarea name="body" rows={14} defaultValue={props.body} />
        </Field>
      </Form>
    </Dialog>
  );
}
