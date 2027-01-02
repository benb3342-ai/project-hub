// The roadmap: initiatives that can span projects, the epics that make them up, and the quarters they fall in.

import { useCallback, useEffect, useState } from "react";
import { type Account, type Initiative, type ProjectSummary, type RoadmapEpic, api, messageOf } from "./api";
import { dayNumber, fromNumber } from "./days";
import { workWords } from "./goals";
import { PeoplePicker } from "./people-picker";
import { Link } from "./router";
import { TypeIcon } from "./type-icons";
import { ConfirmButton, Dialog, Field, Form, Problem, addressOf, formatDate, formatShortDate, textFrom, today } from "./ui";

interface Roadmap {
  initiatives: Initiative[];
  epics: RoadmapEpic[];
  can_add: boolean;
}

/** The dates to draw, and whether they come from the work rather than from someone who chose them. */
interface Span {
  start: string | null;
  end: string | null;
}

/** An epic's own dates, or else those of what is inside it. */
const spanOfEpic = (epic: RoadmapEpic): Span => ({ start: epic.start_date ?? epic.work.start_date ?? epic.due_date, end: epic.due_date ?? epic.work.due_date ?? epic.start_date });
const spanOf = ({ start_date, end_date, work }: Initiative): Span => ({ start: start_date ?? work.start_date ?? end_date, end: end_date ?? work.due_date ?? start_date });

interface Quarter {
  name: string;
  first: number;
  /** The first day of the next one. */
  next: number;
}

/** Every quarter from the one that holds the first day to the one that holds the last. */
function quartersBetween(first: string, last: string): Quarter[] {
  const quarters: Quarter[] = [];
  let [year, quarter] = [Number(first.slice(0, 4)), Math.floor((Number(first.slice(5, 7)) - 1) / 3)];
  const startOf = (place: number) => Math.round(Date.UTC(year, place * 3, 1) / 86_400_000);
  for (;;) {
    const [from, next] = [startOf(quarter), startOf(quarter + 1)];
    if (from > dayNumber(last)) return quarters;
    quarters.push({ name: `Q${quarter + 1} ${year}`, first: from, next });
    quarter = (quarter + 1) % 4;
    if (quarter === 0) year += 1;
  }
}

/** Three quarters ahead is enough to plan in, even when nothing has dates. */
const LEAST_AHEAD = 270;
/** Keeps one date typed wrongly, such as the year 2207, from stretching everything. */
const MOST_EITHER_SIDE = 365 * 5;

export function RoadmapPage({ projects, account }: { projects: ProjectSummary[]; account: Account }) {
  const [roadmap, setRoadmap] = useState<Roadmap | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [closed, setClosed] = useState<ReadonlySet<string>>(new Set());
  const [editing, setEditing] = useState<Initiative | "new" | null>(null);
  const reload = useCallback(async () => setRoadmap(await api("GET", "/roadmap")), []);
  useEffect(() => void reload().catch((cause) => setProblem(messageOf(cause))), [reload]);
  if (!roadmap) return <Problem message={problem} />;

  async function place(epic: RoadmapEpic, initiative: number | null) {
    setProblem(null);
    try {
      await api("PUT", `/items/${epic.id}/initiative`, { initiative_id: initiative });
      await reload();
    } catch (cause) {
      setProblem(messageOf(cause));
    }
  }

  const now = dayNumber(today());
  const dates = [...roadmap.initiatives.map(spanOf), ...roadmap.epics.map(spanOfEpic)]
    .flatMap(({ start, end }) => [start, end])
    .filter((day) => day !== null)
    .filter((day) => Math.abs(dayNumber(day) - now) < MOST_EITHER_SIDE)
    .sort();
  const quarters = quartersBetween([dates[0] ?? today(), today()].sort()[0]!, [dates.at(-1) ?? "", fromNumber(now + LEAST_AHEAD)].sort()[1]!);
  const [first, next] = [quarters[0]!.first, quarters.at(-1)!.next];
  const percent = (day: number) => `${(Math.min(next, Math.max(first, day)) - first) * (100 / (next - first))}%`;

  const toggle = (group: string) => setClosed(new Set(closed.has(group) ? [...closed].filter((other) => other !== group) : [...closed, group]));
  const loose = Map.groupBy(
    roadmap.epics.filter((epic) => epic.initiative_id === null && epic.category !== "done"),
    (epic) => epic.project_name,
  );
  const canChange = (epic: RoadmapEpic) => projects.some((project) => project.id === epic.project_id && project.role !== "viewer");

  const bar = (name: string, { start, end }: Span, done: number, total: number, look = "") => {
    if (!start || !end) return <span className="muted roadmap-undated">No dates yet</span>;
    // Someone can choose a start after the work is due, or an end before it begins.
    const [from, to] = [dayNumber(start), Math.max(dayNumber(start), dayNumber(end))];
    const words = `${name}, ${formatShortDate(start)} to ${formatDate(end)}`;
    return (
      <span className={`roadmap-bar ${look}`} role="img" aria-label={words} title={words} style={{ left: percent(from), right: `calc(100% - ${percent(to + 1)})` }}>
        {total > 0 && <span style={{ width: `${(done / total) * 100}%` }} />}
      </span>
    );
  };
  const lines = (
    <>
      {quarters.slice(1).map((quarter) => (
        <span key={quarter.name} className="roadmap-line" style={{ left: percent(quarter.first) }} />
      ))}
      <span className="roadmap-line now" style={{ left: percent(now) }} />
    </>
  );
  const epicRow = (epic: RoadmapEpic) => (
    <li key={epic.id} className="roadmap-row">
      <div className="roadmap-name">
        <TypeIcon {...epic} />
        <Link href={addressOf(epic.key)} title={`${epic.key} ${epic.title}, in ${epic.project_name}`}>
          {epic.title}
        </Link>
        {canChange(epic) && roadmap.initiatives.length > 0 && (
          <select aria-label={`Initiative for ${epic.title}`} value={epic.initiative_id ?? ""} onChange={(event) => place(epic, Number(event.target.value) || null)}>
            <option value="">No initiative</option>
            {roadmap.initiatives.map((initiative) => (
              <option key={initiative.id} value={initiative.id}>
                {initiative.name}
              </option>
            ))}
          </select>
        )}
      </div>
      <div className="roadmap-track">
        {lines}
        {bar(epic.title, spanOfEpic(epic), epic.work.done, epic.work.total, epic.category === "done" ? "finished" : "")}
      </div>
    </li>
  );

  return (
    <div className="page wide">
      <div className="toolbar">
        <h1>Roadmap</h1>
        {roadmap.can_add && <button onClick={() => setEditing("new")}>Add initiative</button>}
      </div>
      <Problem message={problem} />
      {roadmap.initiatives.length === 0 && (
        <p className="muted explanation">
          An initiative is something larger than an epic, such as opening a new office. It can have epics from several projects. Everyone with an account can see initiatives, but
          only the epics in their own projects.
        </p>
      )}
      <div className="roadmap">
        <div className="roadmap-row heading">
          <div className="roadmap-name" />
          <div className="roadmap-track">
            {quarters.map((quarter) => (
              <span key={quarter.name} style={{ left: percent(quarter.first), width: `calc(${percent(quarter.next)} - ${percent(quarter.first)})` }}>
                {quarter.name}
              </span>
            ))}
          </div>
        </div>
        {roadmap.initiatives.map((initiative) => {
          const group = `initiative ${initiative.id}`;
          const epics = roadmap.epics.filter((epic) => epic.initiative_id === initiative.id);
          return (
            <section key={initiative.id} aria-label={initiative.name}>
              <div className="roadmap-row whole">
                <div className="roadmap-name">
                  <button className="quiet" aria-expanded={!closed.has(group)} aria-label={`Epics in ${initiative.name}`} disabled={epics.length === 0} onClick={() => toggle(group)}>
                    {closed.has(group) ? "▸" : "▾"}
                  </button>
                  <strong title={initiative.description || initiative.name}>{initiative.name}</strong>
                  <span className="muted" title={`Owned by ${initiative.owner_name}`}>
                    {workWords(initiative.work)}
                  </span>
                  {initiative.is_mine && (
                    <button className="quiet" aria-label={`Edit ${initiative.name}`} onClick={() => setEditing(initiative)}>
                      Edit
                    </button>
                  )}
                </div>
                <div className="roadmap-track">
                  {lines}
                  {bar(initiative.name, spanOf(initiative), initiative.work.done, initiative.work.total, "whole")}
                </div>
              </div>
              {!closed.has(group) && <ul>{epics.map(epicRow)}</ul>}
            </section>
          );
        })}
        {[...loose].map(([project, epics]) => (
          <section key={project} aria-label={`Epics in ${project} without an initiative`}>
            <div className="roadmap-row loose">
              <div className="roadmap-name">
                <button className="quiet" aria-expanded={!closed.has(project)} aria-label={`Epics in ${project}`} onClick={() => toggle(project)}>
                  {closed.has(project) ? "▸" : "▾"}
                </button>
                <span className="muted">{project}, not in an initiative</span>
              </div>
              <div className="roadmap-track">{lines}</div>
            </div>
            {!closed.has(project) && <ul>{epics.map(epicRow)}</ul>}
          </section>
        ))}
      </div>
      {editing && (
        <InitiativeForm
          initiative={editing === "new" ? null : editing}
          me={account.id}
          onClose={() => setEditing(null)}
          onSaved={async () => {
            await reload();
            setEditing(null);
          }}
        />
      )}
    </div>
  );
}

function InitiativeForm(props: { initiative: Initiative | null; me: number; onClose: () => void; onSaved: () => Promise<void> }) {
  const { initiative, onClose } = props;
  return (
    <Dialog title={initiative ? "Edit initiative" : "Add initiative"} onClose={onClose}>
      <Form
        submit={initiative ? "Save" : "Add initiative"}
        onCancel={onClose}
        onSubmit={async (data) => {
          const fields = {
            name: textFrom(data, "name"),
            description: textFrom(data, "description"),
            owner_id: Number(data.get("owner_id")),
            start_date: textFrom(data, "start_date") || null,
            end_date: textFrom(data, "end_date") || null,
          };
          await (initiative ? api("PUT", `/initiatives/${initiative.id}`, fields) : api("POST", "/initiatives", fields));
          await props.onSaved();
        }}
      >
        <Field label="Name">
          <input name="name" required maxLength={200} autoFocus defaultValue={initiative?.name} placeholder="Open the Leeds office" />
        </Field>
        <Field label="More about it">
          <textarea name="description" rows={3} maxLength={5000} defaultValue={initiative?.description} />
        </Field>
        <Field label="Owner">
          <PeoplePicker name="owner_id" value={initiative?.owner_id ?? props.me} />
        </Field>
        <div className="pair">
          <Field label="Starts">
            <input name="start_date" type="date" defaultValue={initiative?.start_date ?? ""} />
          </Field>
          <Field label="Ends">
            <input name="end_date" type="date" defaultValue={initiative?.end_date ?? ""} />
          </Field>
        </div>
        <p className="muted">Leave the dates empty to take them from the work inside it.</p>
      </Form>
      {initiative && (
        <ConfirmButton
          label="Delete initiative"
          question={`Delete ${initiative.name}? Its epics stay.`}
          onConfirm={async () => {
            await api("DELETE", `/initiatives/${initiative.id}`);
            await props.onSaved();
          }}
        />
      )}
    </Dialog>
  );
}
