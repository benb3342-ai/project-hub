// Repeating work: tasks that are created by themselves every so often, set up in a project's settings.

import { useCallback, useEffect, useState } from "react";
import { type Details, type Repeat, type Repetition, type Template, api } from "./api";
import { typeOf } from "./choices";
import { useProject } from "./project";
import { Link, withItem } from "./router";
import { TypeIcon } from "./type-icons";
import { ConfirmButton, Dialog, Field, Form, Problem, formatDate, textFrom, today } from "./ui";
import { WorkDetails, detailsFrom, useSkills } from "./work-details";

const WEEKDAY = new Intl.DateTimeFormat("en-GB", { weekday: "long", timeZone: "UTC" });
const PLACES = ["first", "second", "third", "fourth", "last"];

/** Where a day falls in its week and month, in words. */
function placeOf(day: string) {
  const date = new Date(day);
  const number = date.getUTCDate();
  const weekday = WEEKDAY.format(date);
  return {
    weekday,
    inMonth: number > 28 ? `day ${number}, or the last day of shorter months` : `day ${number}`,
    weekdayInMonth: `the ${PLACES[Math.floor((number - 1) / 7)]} ${weekday}`,
  };
}

/** Says how often something repeats, such as "Every month on the second Tuesday". */
export function describeRepetition({ every, unit, start_date }: Repetition): string {
  const place = placeOf(start_date);
  const [noun, on] = {
    day: ["day", ""],
    week: ["week", ` on ${place.weekday}`],
    month: ["month", ` on ${place.inMonth}`],
    weekday: ["month", ` on ${place.weekdayInMonth}`],
  }[unit];
  return `Every ${every === 1 ? noun : `${every} ${noun}s`}${on}`;
}

export function Repeats() {
  const { project, attempt } = useProject();
  const [repeats, setRepeats] = useState<Repeat[]>([]);
  const [problem, setProblem] = useState<string | null>(null);
  const [editing, setEditing] = useState<Repeat | "new" | null>(null);
  const reload = useCallback(async () => setRepeats(await api("GET", `/projects/${project.id}/repeats`)), [project.id]);
  useEffect(() => void reload().catch(() => setProblem("The list of repeating work couldn't be loaded. Reload the page to try again.")), [reload]);
  const change = (action: () => Promise<unknown>) => attempt(async () => void (await action(), await reload()));

  return (
    <section>
      <h2>Repeating work</h2>
      <p className="muted">
        Work that Project Hub creates by itself, such as patching every month. Whoever it is assigned to hears about it in their inbox.
      </p>
      <Problem message={problem} />
      <ul className="settings-list">
        {repeats.map((repeat) => {
          const title = repeat.details.title;
          return (
            <li key={repeat.id}>
              <TypeIcon {...typeOf({ type: repeat.details.type ?? "story", work_type_id: repeat.details.work_type_id ?? null }, project)} />
              <span className="grow">
                {title}
                <br />
                <small className="muted">
                  {describeRepetition(repeat)}. {repeat.is_paused ? "Paused" : `Next on ${formatDate(repeat.next_date)}`}.
                  {repeat.last_key && (
                    <>
                      {" "}
                      Last was <Link href={withItem(repeat.last_key)}>{repeat.last_key}</Link>.
                    </>
                  )}
                </small>
              </span>
              <button aria-label={`Edit ${title}`} onClick={() => setEditing(repeat)}>
                Edit
              </button>
              <button
                aria-label={`${repeat.is_paused ? "Resume" : "Pause"} ${title}`}
                onClick={() => change(() => api("PATCH", `/repeats/${repeat.id}`, { ...repeat, is_paused: !repeat.is_paused }))}
              >
                {repeat.is_paused ? "Resume" : "Pause"}
              </button>
              <ConfirmButton
                label="Delete"
                question={`Stop creating “${title}”? Work it has already created stays. This can't be undone.`}
                onConfirm={() => change(() => api("DELETE", `/repeats/${repeat.id}`))}
              />
            </li>
          );
        })}
      </ul>
      <button onClick={() => setEditing("new")}>New repeating work</button>
      {editing && (
        <RepeatForm
          repeat={editing === "new" ? undefined : editing}
          details={editing === "new" ? { type: "task" } : editing.details}
          onSaved={reload}
          onClose={() => setEditing(null)}
        />
      )}
    </section>
  );
}

/** Changes some repeating work, or sets up more if there is no `repeat`. */
export function RepeatForm(props: { repeat?: Repeat; details: Details; onSaved?: () => Promise<unknown>; onClose: () => void }) {
  const { repeat } = props;
  const { project, refresh } = useProject();
  const skills = useSkills();
  const [when, setWhen] = useState<Repetition>(repeat ?? { every: 1, unit: "week", start_date: today() });
  const [details, setDetails] = useState(props.details);
  /** Goes up when a template is filled in, to start the details afresh. */
  const [filled, setFilled] = useState(0);
  const [problem, setProblem] = useState<string | null>(null);
  if (!skills) return null;

  async function fillIn(id: string) {
    try {
      setDetails((await api<Template>("GET", `/templates/${id}`)).details);
      setFilled(filled + 1);
      setProblem(null);
    } catch {
      setProblem("That template couldn't be loaded. Try again.");
    }
  }

  const plural = when.every === 1 ? "" : "s";
  const place = when.start_date ? placeOf(when.start_date) : null;
  return (
    <Dialog title={repeat ? "Edit repeating work" : "New repeating work"} className="details-dialog" onClose={props.onClose}>
      <Form
        submit="Save"
        onCancel={props.onClose}
        onSubmit={async (data) => {
          const body = {
            ...when,
            details: detailsFrom(data, project),
            due_after: textFrom(data, "due_after") === "" ? null : Number(data.get("due_after")),
            is_for_sprint: data.has("is_for_sprint"),
            is_paused: repeat?.is_paused ?? false,
          };
          await (repeat ? api("PATCH", `/repeats/${repeat.id}`, body) : api("POST", `/projects/${project.id}/repeats`, body));
          await Promise.all([refresh(), props.onSaved?.()]);
          props.onClose();
        }}
      >
        <fieldset>
          <legend>When</legend>
          <div className="pair">
            <label>
              Every{" "}
              <input
                type="number"
                min="1"
                max="60"
                required
                className="short-number"
                value={when.every || ""}
                onChange={(event) => setWhen({ ...when, every: Number(event.target.value) })}
              />
            </label>
            <select aria-label="Days, weeks or months" value={when.unit} onChange={(event) => setWhen({ ...when, unit: event.target.value as Repetition["unit"] })}>
              <option value="day">day{plural}</option>
              <option value="week">week{plural}</option>
              <option value="month">month{plural}, same date</option>
              <option value="weekday">month{plural}, same weekday</option>
            </select>
            <label>
              starting on{" "}
              <input type="date" required value={when.start_date} onChange={(event) => setWhen({ ...when, start_date: event.target.value })} />
            </label>
          </div>
          <p className="muted" role="status">
            {place && when.every > 0 && `${describeRepetition(when)}.`}
          </p>
          <div className="pair">
            <label>
              Due{" "}
              <input name="due_after" type="number" min="0" max="365" className="short-number" defaultValue={repeat?.due_after ?? ""} aria-label="Days until it is due" />{" "}
              days after it starts
            </label>
            <span className="muted">Leave empty for no due date.</span>
          </div>
          <label className="check">
            <input type="checkbox" name="is_for_sprint" defaultChecked={repeat?.is_for_sprint} /> Put it in the team's running sprint, if there is one
          </label>
        </fieldset>
        {project.templates.length > 0 && (
          <Field label="Fill in from a template (optional)">
            <select value="" onChange={(event) => void fillIn(event.target.value)}>
              <option value="">Choose a template</option>
              {project.templates.map((template) => (
                <option key={template.id} value={template.id}>
                  {template.name}
                </option>
              ))}
            </select>
          </Field>
        )}
        <Problem message={problem} />
        <WorkDetails key={filled} details={details} skills={skills} isTitleNeeded />
      </Form>
    </Dialog>
  );
}
