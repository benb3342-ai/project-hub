// Brings in work items from a CSV file. The server works out what each row would become, and this shows it to check first.

import { type ReactNode, useEffect, useState } from "react";
import { type Item, type Named, type Project, api, messageOf } from "./api";
import { assignableTo, sprintsFor, typesIn } from "./choices";
import { ItemIcon, useProject } from "./project";
import { Dialog, Field, Form, PRIORITY_NAMES, Problem, formatDate } from "./ui";

const MAX_SIZE = 20 * 1024 * 1024;

/** The built-in fields a column can fill, in the order to show them. */
const FIELDS = {
  title: "Title",
  type: "Type",
  description: "Description",
  state_id: "Status",
  assignee_id: "Assignee",
  helper_ids: "Helpers",
  priority: "Priority",
  sprint_id: "Sprint",
  team_id: "Team",
  label_ids: "Labels",
  points: "Points",
  hours: "Hours",
  skill_id: "Skill needed",
  start_date: "Starts",
  due_date: "Due",
  number: "Number in the other tool",
  parent_id: "Parent",
  is_private: "Private",
};
/** A built-in field, or one of the project's own as "field:" and its id. */
type FieldName = keyof typeof FIELDS | `field:${number}`;

type Choice = number | string | null;

interface Preview {
  column_names: string[];
  columns: Partial<Record<FieldName, number | null>>;
  /** Values in the file that aren't exactly one of ours, and the best guess for each. */
  matches: { field: FieldName; value: string; key: string; count: number; choice: Choice }[];
  is_day_first: boolean;
  is_date_order_clear: boolean;
  hours_in: string;
  count: number;
  sample: (Pick<Item, "type" | "work_type_id"> & { row: number; title: string; parent: string; state_id: number | null; assignee_id: number | null; due_date: string | null })[];
  problems: { row: number; text: string }[];
  problem_count: number;
  new_labels: string[];
  new_sprint_count: number;
  already_here: number;
}

/** What someone has changed from the server's guesses. */
interface Settings {
  columns?: Preview["columns"];
  choices: Partial<Record<FieldName, Record<string, Choice>>>;
  is_day_first?: boolean;
  hours_in?: string;
  keep_numbers: boolean;
}

const FIRST_SETTINGS: Settings = { choices: {}, keep_numbers: true };

/** Reads a file as text. Excel has several ways of saving letters such as é. */
async function textOf(file: File): Promise<string> {
  if (file.size > MAX_SIZE) throw new Error(`${file.name} is over the 20 MB limit.`);
  const bytes = new Uint8Array(await file.arrayBuffer());
  const startsWith = (...start: number[]) => start.every((byte, index) => bytes[index] === byte);
  if (startsWith(0x50, 0x4b) || startsWith(0xd0, 0xcf)) {
    throw new Error("That is an Excel workbook. In Excel, choose File, Save As, then “CSV UTF-8”, and choose the new file here.");
  }
  if (startsWith(0xff, 0xfe)) return new TextDecoder("utf-16le").decode(bytes);
  if (startsWith(0xfe, 0xff)) return new TextDecoder("utf-16be").decode(bytes);
  try {
    return new TextDecoder("utf-8", { fatal: true }).decode(bytes);
  } catch {
    return new TextDecoder("windows-1252").decode(bytes);
  }
}

export function ImportButton() {
  const [open, setOpen] = useState(false);
  return (
    <>
      <button onClick={() => setOpen(true)}>Import</button>
      {open && <ImportDialog onClose={() => setOpen(false)} />}
    </>
  );
}

const count = (number: number, one: string, many = `${one}s`) => `${number} ${number === 1 ? one : many}`;

function ImportDialog({ onClose }: { onClose: () => void }) {
  const { project, attempt } = useProject();
  const [text, setText] = useState<string | null>(null);
  const [settings, setSettings] = useState(FIRST_SETTINGS);
  const [preview, setPreview] = useState<Preview | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [created, setCreated] = useState<number | null>(null);
  const [skills, setSkills] = useState<Named[]>([]);
  const address = `/projects/${project.id}/import`;

  useEffect(() => void api<Named[]>("GET", "/skills").then(setSkills, () => {}), []);

  useEffect(() => {
    if (text === null) return;
    let current = true;
    api<Preview>("POST", address, { ...settings, text, is_preview: true }).then(
      (latest) => {
        if (!current) return;
        setPreview(latest);
        setProblem(null);
      },
      (cause) => current && setProblem(messageOf(cause)),
    );
    return () => {
      current = false;
    };
  }, [address, text, settings]);

  async function choose(file: File | undefined) {
    if (!file) return;
    setPreview(null);
    setText(null);
    setProblem(null);
    setSettings(FIRST_SETTINGS);
    try {
      setText(await textOf(file));
    } catch (cause) {
      setProblem(messageOf(cause));
    }
  }

  async function save() {
    const result = await api<{ created: number }>("POST", address, { ...settings, text, is_preview: false });
    setCreated(result.created);
    await attempt(async () => {});
  }

  if (created !== null) {
    return (
      <Dialog title="Import work items" onClose={onClose}>
        <p role="status">Imported {count(created, "work item")}. They are at the end of the backlog.</p>
        <button className="primary" autoFocus onClick={onClose}>
          Done
        </button>
      </Dialog>
    );
  }
  return (
    <Dialog title="Import work items" className="import-dialog" onClose={onClose}>
      <div className="form">
        <Field label="CSV file" hint="From Excel, Jira, Azure DevOps or Project Hub. You can check everything before it is added.">
          <input type="file" accept=".csv,.txt,.tsv,text/csv" onChange={(event) => void choose(event.target.files?.[0])} />
        </Field>
        <Problem message={problem} />
      </div>
      {!preview && (
        <div className="buttons">
          <button onClick={onClose}>Cancel</button>
        </div>
      )}
      {preview && (
        <Form submit={`Import ${count(preview.count, "work item")}`} onCancel={onClose} onSubmit={save}>
          <Check preview={preview} settings={settings} setSettings={setSettings} skills={skills} />
        </Form>
      )}
    </Dialog>
  );
}

/** Everything to look over before importing. */
function Check(props: { preview: Preview; settings: Settings; setSettings: (settings: Settings) => void; skills: Named[] }) {
  const { preview, settings, setSettings, skills } = props;
  const { project } = useProject();
  const columns = settings.columns ?? preview.columns;
  const nameIn = (list: Named[], id: number | null) => list.find((option) => option.id === id)?.name ?? "";
  const own = Object.fromEntries(project.fields.map((field) => [`field:${field.id}`, field.name]));
  const names = { ...FIELDS, ...own } as Record<FieldName, string>;
  const offered = (Object.keys(names) as FieldName[]).filter((field) => {
    if (field === "team_id") return project.teams.length > 1;
    return field !== "skill_id" || skills.length > 0;
  });
  const matches = preview.matches.filter((match) => offered.includes(match.field));
  const hasNumbers = columns.number != null;

  return (
    <>
      <h3>Which column holds what?</h3>
      <div className="properties">
        {offered.map((field) => (
          <Field key={field} label={names[field]}>
            <select
              value={columns[field] ?? ""}
              onChange={(event) =>
                setSettings({ ...settings, columns: { ...columns, [field]: event.target.value === "" ? null : Number(event.target.value) } })
              }
            >
              <option value="">{field === "title" ? "Choose a column" : "Not in this file"}</option>
              {preview.column_names.map((name, index) => (
                <option key={index} value={index}>
                  {name}
                </option>
              ))}
            </select>
          </Field>
        ))}
        {!preview.is_date_order_clear && (
          <Field label="03/04/2027 means">
            <select
              value={String(settings.is_day_first ?? preview.is_day_first)}
              onChange={(event) => setSettings({ ...settings, is_day_first: event.target.value === "true" })}
            >
              <option value="true">3 April 2027</option>
              <option value="false">4 March 2027</option>
            </select>
          </Field>
        )}
        {columns.hours != null && (
          <Field label="Hours are written in">
            <select value={settings.hours_in ?? preview.hours_in} onChange={(event) => setSettings({ ...settings, hours_in: event.target.value })}>
              <option value="hours">Hours</option>
              <option value="minutes">Minutes</option>
              <option value="seconds">Seconds</option>
            </select>
          </Field>
        )}
      </div>

      {matches.length > 0 && (
        <>
          <h3>What should these become?</h3>
          <div className="scroll-box">
            <table>
              <thead>
                <tr>
                  <th>In the file</th>
                  <th>Rows</th>
                  <th>Becomes</th>
                </tr>
              </thead>
              <tbody>
                {matches.map(({ field, value, key, count: rows, choice }) => {
                  const chosen = settings.choices[field] ?? {};
                  return (
                    <tr key={`${field} ${key}`}>
                      <td>
                        <span className="muted">{names[field]}</span> {value}
                      </td>
                      <td>{rows}</td>
                      <td>
                        <select
                          aria-label={`${names[field]} ${value} becomes`}
                          value={JSON.stringify(key in chosen ? chosen[key] : choice)}
                          onChange={(event) =>
                            setSettings({
                              ...settings,
                              choices: { ...settings.choices, [field]: { ...chosen, [key]: JSON.parse(event.target.value) as Choice } },
                            })
                          }
                        >
                          {choicesFor(field, project, skills).map(([stored, name]) => (
                            <option key={JSON.stringify(stored)} value={JSON.stringify(stored)}>
                              {name}
                            </option>
                          ))}
                        </select>
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
        </>
      )}

      {preview.sample.length > 0 && (
        <>
          <h3>{preview.count > preview.sample.length ? `The first ${preview.sample.length} of ${preview.count}` : "What will be added"}</h3>
          <div className="scroll-box">
            <table aria-label="What will be added">
              <thead>
                <tr>
                  <th>Title</th>
                  <th>Status</th>
                  <th>Assignee</th>
                  <th>Due</th>
                  <th>Parent</th>
                </tr>
              </thead>
              <tbody>
                {preview.sample.map((item) => (
                  <tr key={item.row}>
                    <td>
                      <ItemIcon item={item} /> {item.title}
                    </td>
                    <td>{nameIn(project.states, item.state_id) || <span className="muted">First column</span>}</td>
                    <td>{nameIn(project.members, item.assignee_id)}</td>
                    <td>{item.due_date && formatDate(item.due_date)}</td>
                    <td>{item.parent}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </>
      )}

      {preview.problem_count > 0 && (
        <>
          <h3>{count(preview.problem_count, "thing")} to check</h3>
          <ul className="scroll-box">
            {preview.problems.map(({ row, text }, index) => (
              <li key={index}>
                <span className="muted">Row {row}</span> {text}
              </li>
            ))}
            {preview.problem_count > preview.problems.length && <li>And {preview.problem_count - preview.problems.length} more.</li>}
          </ul>
        </>
      )}

      {preview.already_here > 0 && (
        <Note>
          {count(preview.already_here, "row has", "rows have")} the number of a work item already in this project. Importing adds new copies and doesn't
          change the ones you have.
        </Note>
      )}
      {preview.new_labels.length > 0 && <Note>New labels: {preview.new_labels.join(", ")}</Note>}
      {preview.new_sprint_count > 0 && <Note>{count(preview.new_sprint_count, "new sprint")} will be made, without dates.</Note>}
      {hasNumbers && (
        <label className="check">
          <input
            type="checkbox"
            checked={settings.keep_numbers}
            onChange={(event) => setSettings({ ...settings, keep_numbers: event.target.checked })}
          />
          Add each item's number in the other tool to its description, so a search still finds it
        </label>
      )}
    </>
  );
}

const Note = ({ children }: { children: ReactNode }) => <p className="notice">{children}</p>;

/** What a value in the file can become, as what to store and its name. */
function choicesFor(field: FieldName, project: Project, skills: Named[]): [Choice, string][] {
  const named = (list: Named[]) => list.map(({ id, name }): [Choice, string] => [id, name]);
  switch (field) {
    case "type":
      return typesIn(project).map((type) => [type.work_type_id ?? type.type, type.name]);
    case "priority":
      return Object.entries(PRIORITY_NAMES);
    case "state_id":
      return named(project.states);
    case "assignee_id":
      return [[null, "Unassigned"], ...named(assignableTo(project))];
    case "sprint_id":
      return [[null, "Backlog"], ["new", "A new sprint"], ...named(sprintsFor(project))];
    case "team_id": {
      // Work that names no team goes to the project's first one, as it does everywhere else.
      const [first, ...others] = project.teams.toSorted((a, b) => a.id - b.id);
      return [[null, first!.name], ...named(others)];
    }
    case "skill_id":
      return [[null, "None"], ...named(skills)];
    default:
      return [[null, "Leave it empty"], ...named(project.fields.find((own) => field === `field:${own.id}`)?.options ?? [])];
  }
}
