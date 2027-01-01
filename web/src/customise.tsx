// The settings for a project's own types of work and its own fields.

import { useState } from "react";
import { type FieldKind, type OwnField, type WorkType, api } from "./api";
import { typeKey, typesIn } from "./choices";
import { useProject } from "./project";
import { COLOURS, ICONS, TypeIcon } from "./type-icons";
import { ConfirmButton, Field, Form, Popover, Rename, textFrom } from "./ui";

const LEVEL_NAMES: Record<WorkType["base"], string> = {
  epic: "Large, like an epic",
  feature: "Like a feature",
  story: "Like a story",
  task: "Small, like a task",
};

const KIND_NAMES: Record<FieldKind, string> = {
  text: "Text",
  number: "Number",
  date: "Date",
  choice: "List of choices",
  checkbox: "Tick box",
};

const count = (number: number) => `${number} work ${number === 1 ? "item" : "items"}`;

const PLURALS: Record<WorkType["base"], string> = { epic: "epics", feature: "features", story: "stories", task: "tasks" };
/** What happens to work whose type is deleted. */
const becomes = (number: number, base: WorkType["base"]) =>
  number === 0 ? "No work has this type." : number === 1 ? `The one work item with it becomes a plain ${base}.` : `The ${number} work items with it become ${PLURALS[base]}.`;

export function WorkTypes() {
  const { project, items, attempt, refresh } = useProject();
  const [look, setLook] = useState({ icon: "warning", colour: "red" });
  const change = (id: number, changes: Partial<WorkType>) => attempt(() => api("PATCH", `/types/${id}`, changes));
  const builtIn = typesIn(project).filter((option) => option.work_type_id === null);
  const levels = Object.entries(LEVEL_NAMES).map(([value, name]) => (
    <option key={value} value={value}>
      {name}
    </option>
  ));

  return (
    <section>
      <h2>Types of work</h2>
      <p className="muted">
        Every project has these. Add your own beside them, such as Risk, Change or Site visit. The level decides what a type can hold and go inside.
      </p>
      <p className="type-list">
        {builtIn.map((option) => (
          <span key={option.key}>
            <span aria-hidden="true"><TypeIcon {...option} /></span> {option.name}
          </span>
        ))}
      </p>
      <ul className="settings-list">
        {project.types.map((type) => (
          <li key={type.id}>
            <LookPicker name={type.name} icon={type.icon} colour={type.colour} onPick={(changes) => change(type.id, changes)} />
            <Rename className="grow" what="Type name" value={type.name} onSave={(name) => change(type.id, { name })} />
            <select
              aria-label={`Level of ${type.name}`}
              value={type.base}
              onChange={(event) => change(type.id, { base: event.target.value as WorkType["base"] })}
            >
              {levels}
            </select>
            <ConfirmButton
              label="Delete"
              question={`Delete the type ${type.name}? ${becomes(items.filter((item) => item.work_type_id === type.id).length, type.base)} This can't be undone.`}
              onConfirm={() => attempt(() => api("DELETE", `/types/${type.id}`))}
            />
          </li>
        ))}
      </ul>
      <Form
        className="inline-form"
        submit="Add type"
        clearAfter
        onSubmit={async (data) => {
          await api("POST", `/projects/${project.id}/types`, { name: textFrom(data, "name"), base: textFrom(data, "base"), ...look });
          await refresh();
        }}
      >
        <LookPicker name="the new type" {...look} onPick={(changes) => setLook({ ...look, ...changes })} />
        <input name="name" required maxLength={50} placeholder="Type name" aria-label="New type name" />
        <select name="base" aria-label="Level of the new type" defaultValue="story">
          {levels}
        </select>
      </Form>
    </section>
  );
}

/** A button showing an icon, which opens the icons and colours to choose from. */
function LookPicker(props: { name: string; icon: string; colour: string; onPick: (changes: { icon?: string; colour?: string }) => void }) {
  const { icon, colour, onPick } = props;
  return (
    <Popover label={<TypeIcon type="story" type_name={`Icon for ${props.name}`} type_icon={icon} type_colour={colour} />}>
      {() => (
        <>
          <div className="look-choices" role="group" aria-label="Icon">
            {Object.entries(ICONS).map(([value, { name }]) => (
              <button key={value} type="button" className="quiet" aria-pressed={value === icon} onClick={() => onPick({ icon: value })}>
                <TypeIcon type="story" type_name={name} type_icon={value} type_colour={colour} />
              </button>
            ))}
          </div>
          <div className="look-choices" role="group" aria-label="Colour">
            {COLOURS.map((value) => (
              <button key={value} type="button" className="quiet" aria-pressed={value === colour} aria-label={value} title={value} onClick={() => onPick({ colour: value })}>
                <span className={`swatch colour-${value}`} />
              </button>
            ))}
          </div>
        </>
      )}
    </Popover>
  );
}

export function OwnFields() {
  const { project, items, attempt, refresh } = useProject();
  const [kind, setKind] = useState<FieldKind>("text");
  const change = (id: number, changes: object) => attempt(() => api("PATCH", `/fields/${id}`, changes));
  const filledIn = (field: OwnField) => items.filter((item) => field.id in item.field_values).length;

  return (
    <section>
      <h2>Your own fields</h2>
      <p className="muted">
        Add details that this project needs, such as Customer, Site or Asset number. They appear on work items, and you can search, filter and sort by
        them, and take them to and from Excel.
      </p>
      <ul className="settings-list">
        {project.fields.map((field, index) => (
          <li key={field.id}>
            <Rename className="grow" what="Field name" value={field.name} onSave={(name) => change(field.id, { name })} />
            <span className="muted">{KIND_NAMES[field.kind]}</span>
            <ShownOn field={field} onChange={(shown_on) => change(field.id, { shown_on })} />
            {field.kind === "choice" && <Choices field={field} />}
            <button aria-label={`Move ${field.name} up`} disabled={index === 0} onClick={() => change(field.id, { position: index - 1 })}>
              ↑
            </button>
            <button
              aria-label={`Move ${field.name} down`}
              disabled={index === project.fields.length - 1}
              onClick={() => change(field.id, { position: index + 1 })}
            >
              ↓
            </button>
            <ConfirmButton
              label="Delete"
              question={`Delete the field ${field.name}? It is filled in on ${count(filledIn(field))}, and what is there will go too. This can't be undone.`}
              onConfirm={() => attempt(() => api("DELETE", `/fields/${field.id}`))}
            />
          </li>
        ))}
      </ul>
      <Form
        submit="Add field"
        clearAfter
        onSubmit={async (data) => {
          await api("POST", `/projects/${project.id}/fields`, { name: textFrom(data, "name"), kind, options: lines(textFrom(data, "options")) });
          await refresh();
        }}
      >
        <div className="pair">
          <Field label="Name">
            <input name="name" required maxLength={50} placeholder="Customer" aria-label="New field name" />
          </Field>
          <Field label="Holds">
            <select aria-label="What the new field holds" value={kind} onChange={(event) => setKind(event.target.value as FieldKind)}>
              {Object.entries(KIND_NAMES).map(([value, name]) => (
                <option key={value} value={value}>
                  {name}
                </option>
              ))}
            </select>
          </Field>
        </div>
        {kind === "choice" && (
          <Field label="Choices" hint="One on each line. You can change these later.">
            <textarea name="options" rows={4} required />
          </Field>
        )}
      </Form>
    </section>
  );
}

const lines = (text: string) =>
  text
    .split("\n")
    .map((line) => line.trim())
    .filter(Boolean);

/** Picks the types of work that show a field. */
function ShownOn({ field, onChange }: { field: OwnField; onChange: (types: string[]) => void }) {
  const { project } = useProject();
  const { shown_on } = field;
  const types = typesIn(project);
  const names = types.filter((type) => shown_on.includes(typeKey(type))).map((type) => type.name);
  const label = names.length === 0 ? "On all work" : names.length > 2 ? `On ${names.length} types` : `On ${names.join(" and ")}`;
  return (
    <Popover label={label}>
      {() => (
        <div className="filter-choices" role="group" aria-label={`Show ${field.name} on`}>
          <label className="check">
            <input type="checkbox" checked={shown_on.length === 0} disabled={shown_on.length === 0} onChange={() => onChange([])} />
            All work
          </label>
          <ul>
            {types.map((type) => (
              <li key={type.key}>
                <label className="check">
                  <input
                    type="checkbox"
                    checked={shown_on.includes(type.key)}
                    onChange={(event) => onChange(event.target.checked ? [...shown_on, type.key] : shown_on.filter((key) => key !== type.key))}
                  />
                  <span>
                    <span aria-hidden="true"><TypeIcon {...type} /></span> {type.name}
                  </span>
                </label>
              </li>
            ))}
          </ul>
          <small className="muted">Work that already has something in this field shows it too.</small>
        </div>
      )}
    </Popover>
  );
}

/** Changes what a field lets people choose from. */
function Choices({ field }: { field: OwnField }) {
  const { items, attempt, refresh } = useProject();
  return (
    <Popover label={`${field.options.length} ${field.options.length === 1 ? "choice" : "choices"}`}>
      {() => (
        <div className="option-list">
          <ul aria-label={`Choices for ${field.name}`}>
            {field.options.map((option) => (
              <li key={option.id}>
                <Rename
                  className="grow"
                  what="Choice"
                  maxLength={100}
                  value={option.name}
                  onSave={(name) => attempt(() => api("PATCH", `/field-options/${option.id}`, { name }))}
                />
                <ConfirmButton
                  label="Delete"
                  question={`Delete ${option.name}? It is chosen on ${count(items.filter((item) => item.field_values[field.id] === option.id).length)}, where ${field.name} will be left empty. This can't be undone.`}
                  onConfirm={() => attempt(() => api("DELETE", `/field-options/${option.id}`))}
                />
              </li>
            ))}
          </ul>
          <Form
            submit="Add choices"
            clearAfter
            onSubmit={async (data) => {
              await api("POST", `/fields/${field.id}/options`, { names: lines(textFrom(data, "names")) });
              await refresh();
            }}
          >
            <textarea name="names" rows={2} required aria-label={`New choices for ${field.name}`} placeholder="One on each line" />
          </Form>
        </div>
      )}
    </Popover>
  );
}
