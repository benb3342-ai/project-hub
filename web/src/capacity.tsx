// Who has time for a sprint: each person's hours, less their days off, against the work they have in it.

import { useCallback, useEffect, useState } from "react";
import { type Capacity, type DaysOff, type Item, type Member, type Project, type Sprint, api, messageOf } from "./api";
import { assignableTo, isLarge } from "./choices";
import { dayNumber } from "./days";
import { ItemIcon, useProject } from "./project";
import { Link, withItem } from "./router";
import { SprintChoice, sprintDates } from "./sprints";
import { Avatar, ConfirmButton, Dialog, Field, Form, Problem, formatShortDate, textFrom, today } from "./ui";
import { hoursOn } from "./working-days";

const hours = (value: number) => `${Math.round(value * 10) / 10} h`;
const count = (number: number, word: string) => `${number} ${word}${number === 1 ? "" : "s"}`;

/** Hours that are left to do. Time already spent on a work item comes off its estimate. */
const hoursLeft = (item: Item) => Math.max(0, (item.hours ?? 0) - item.hours_spent);
const totalLeft = (work: Item[]) => work.reduce((sum, item) => sum + hoursLeft(item), 0);

interface Row {
  /** Null for work that nobody has yet. */
  person: { id: number; name: string } | null;
  /** The percentage of their week that the team has, or null if they aren't in it. */
  share: number | null;
  daysOff: DaysOff[];
  available: number;
  work: Item[];
}

/** The hours someone can work, leaving out holidays, between two days, which both count. */
function hoursAvailable(project: Project, share: number, daysOff: DaysOff[], from: string, to: string): number {
  let total = 0;
  for (let day = dayNumber(from); day <= dayNumber(to); day++) {
    const off = daysOff.find((entry) => dayNumber(entry.start_date) <= day && dayNumber(entry.end_date) >= day);
    total += hoursOn(project, day) * (off ? (off.is_half ? 0.5 : 0) : 1);
  }
  return (total * share) / 100;
}

/** Everyone in the sprint's team, and anyone else who has work in it. */
function rowsFor(project: Project, sprint: Sprint, work: Item[], capacity: Capacity, from: string, to: string): Row[] {
  const shares = new Map(capacity.time_shares.filter((entry) => entry.team_id === sprint.team_id).map((entry) => [entry.user_id, entry.time_share]));
  const workers = assignableTo(project);
  const rows = project.members.map((person): Row => {
    const share = workers.includes(person) ? (shares.get(person.id) ?? null) : null;
    const daysOff = capacity.days_off.filter((entry) => entry.user_id === person.id && entry.start_date <= to && entry.end_date >= from);
    return {
      person,
      share,
      daysOff,
      available: hoursAvailable(project, share ?? 0, daysOff, from, to),
      work: work.filter((item) => item.assignee_id === person.id),
    };
  });
  const unassigned = work.filter((item) => !project.members.some((member) => member.id === item.assignee_id));
  return [
    ...rows.filter((row) => row.share !== null || row.work.length > 0),
    ...(unassigned.length > 0 ? [{ person: null, share: null, daysOff: [], available: 0, work: unassigned }] : []),
  ];
}

export function CapacityScreen({ sprintId }: { sprintId: number | null }) {
  const { project, items, stateOf } = useProject();
  const [capacity, setCapacity] = useState<Capacity | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [planning, setPlanning] = useState<number | "anyone" | null>(null);
  const reload = useCallback(async () => setCapacity(await api<Capacity>("GET", `/projects/${project.id}/capacity`)), [project.id]);
  // `items` changes whenever the project reloads, which keeps this up to date too.
  useEffect(() => void reload().catch((cause) => setProblem(messageOf(cause))), [reload, items]);

  const sprints = project.sprints
    .filter((sprint) => sprint.status !== "completed")
    .sort((a, b) => a.status.localeCompare(b.status) || (a.start_date ?? "9").localeCompare(b.start_date ?? "9") || a.id - b.id);
  const sprint = sprints.find((option) => option.id === sprintId) ?? sprints[0];
  if (!capacity) return <Problem message={problem} />;

  async function saveShare(personId: number, share: number) {
    setProblem(null);
    await api("PATCH", `/teams/${sprint?.team_id}/members/${personId}`, { time_share: share }).catch((cause) => setProblem(messageOf(cause)));
    await reload().catch(() => {});
  }

  const work = items.filter(
    (item) => item.sprint_id === sprint?.id && !isLarge(item) && !["done", "cancelled"].includes(stateOf(item)?.category ?? ""),
  );
  const unestimated = work.filter((item) => item.hours === null).length;
  // Days that have gone can't be worked, so a running sprint counts from today.
  const from = sprint?.start_date && sprint.start_date > today() ? sprint.start_date : today();

  return (
    <section>
      <div className="toolbar">
        {sprint && <SprintChoice sprints={sprints} chosen={sprint} screen="capacity" />}
        {sprint && <span className="muted">{sprintDates(sprint)}</span>}
        <span className="space" />
        <button onClick={() => setPlanning("anyone")}>Days off</button>
      </div>
      <Problem message={problem} />
      {!sprint ? (
        <p className="muted">There is no sprint to plan. Create one to see who has time for its work.</p>
      ) : !sprint.start_date || !sprint.end_date ? (
        <p className="muted">Give {sprint.name} a start and an end date to see how much time people have.</p>
      ) : sprint.end_date < today() ? (
        <p className="muted">{sprint.name} should have ended by now, so there is no time left in it.</p>
      ) : (
        <>
          <p className="muted">
            {from > sprint.start_date ? "Hours from today to the end of the sprint" : "Hours in the sprint"}, against the hours left on unfinished work.
          </p>
          {unestimated > 0 && (
            <p className="notice">
              {count(unestimated, "work item")} {unestimated === 1 ? "has" : "have"} no hours, so {unestimated === 1 ? "it isn't" : "they aren't"} counted
              here.
            </p>
          )}
          <CapacityTable
            rows={rowsFor(project, sprint, work, capacity, from, sprint.end_date)}
            from={from}
            to={sprint.end_date}
            onShare={saveShare}
            onDaysOff={setPlanning}
          />
        </>
      )}
      {planning !== null && <DaysOffDialog personId={planning} daysOff={capacity.days_off} onChanged={reload} onClose={() => setPlanning(null)} />}
    </section>
  );
}

/** One person can change their own time, and project admins can change anyone's. */
function useCanPlan() {
  const { account, isAdmin } = useProject();
  return (personId: number) => isAdmin || personId === account.id;
}

function CapacityTable(props: {
  rows: Row[];
  from: string;
  to: string;
  onShare: (personId: number, share: number) => Promise<void>;
  onDaysOff: (personId: number) => void;
}) {
  const { rows } = props;
  const canPlan = useCanPlan();
  const [opened, setOpened] = useState<(number | null)[]>([]);
  const available = rows.reduce((sum, row) => sum + row.available, 0);
  const needed = rows.reduce((sum, row) => sum + totalLeft(row.work), 0);
  // Every bar has the same scale, so that they can be compared.
  const longest = Math.max(1, ...rows.map((row) => Math.max(row.available, totalLeft(row.work))));

  return (
    <div className="capacity">
      <table>
        <thead>
          <tr>
            <th>Person</th>
            <th>Time for this team</th>
            <th>Days off</th>
            <th>Work</th>
            <th className="number">Needed</th>
            <th className="number">Available</th>
            <th>Balance</th>
          </tr>
        </thead>
        {rows.map(({ person, share, daysOff, available, work }) => {
          const id = person?.id ?? null;
          const isOpen = opened.includes(id);
          const needed = totalLeft(work);
          const name = person?.name ?? "Nobody yet";
          return (
            <tbody key={id}>
              <tr>
                <th scope="row">
                  <span className="person">
                    {person && <Avatar name={name} />} {name}
                  </span>
                </th>
                <td>
                  {person && share === null && <span className="muted">Not in this team</span>}
                  {person && share !== null && (canPlan(person.id) ? <ShareBox name={name} share={share} onSave={(value) => props.onShare(person.id, value)} /> : `${share}%`)}
                </td>
                <td>
                  {person &&
                    (canPlan(person.id) ? (
                      <button className="quiet" aria-label={`Days off for ${name}`} onClick={() => props.onDaysOff(person.id)}>
                        <DaysOffText daysOff={daysOff} from={props.from} to={props.to} none="Add" />
                      </button>
                    ) : (
                      <DaysOffText daysOff={daysOff} from={props.from} to={props.to} none="None" />
                    ))}
                </td>
                <td>
                  {work.length === 0 ? (
                    <span className="muted">None</span>
                  ) : (
                    <button
                      className="quiet"
                      aria-expanded={isOpen}
                      aria-label={`${count(work.length, "item")} for ${name}`}
                      onClick={() => setOpened(isOpen ? opened.filter((other) => other !== id) : [...opened, id])}
                    >
                      <span aria-hidden="true">{isOpen ? "▾" : "▸"}</span> {count(work.length, "item")}
                    </button>
                  )}
                </td>
                <td className="number">{hours(needed)}</td>
                <td className="number">{person && hours(available)}</td>
                <td>{person && <Balance needed={needed} available={available} longest={longest} />}</td>
              </tr>
              {isOpen && work.length > 0 && (
                <tr>
                  <td colSpan={7}>
                    <ul className="rows" aria-label={`Work for ${name}`}>
                      {work.map((item) => (
                        <li key={item.id}>
                          <Link className="row" href={withItem(item.key)}>
                            <ItemIcon item={item} />
                            <span className="key">{item.key}</span>
                            <span className="title">{item.title}</span>
                            <span className="muted">
                              {item.hours === null ? "No hours" : `${hours(hoursLeft(item))} left`}
                              {item.hours !== null && item.hours_spent > 0 && ` of ${hours(item.hours)}`}
                            </span>
                          </Link>
                        </li>
                      ))}
                    </ul>
                  </td>
                </tr>
              )}
            </tbody>
          );
        })}
        <tfoot>
          <tr>
            <th scope="row" colSpan={4}>
              Everyone
            </th>
            <td className="number">{hours(needed)}</td>
            <td className="number">{hours(available)}</td>
            <td>
              <BalanceWords needed={needed} available={available} />
            </td>
          </tr>
        </tfoot>
      </table>
    </div>
  );
}

/** A percentage that saves when someone finishes editing it. */
function ShareBox({ name, share, onSave }: { name: string; share: number; onSave: (share: number) => void }) {
  return (
    <span className="share">
      <input
        key={share}
        type="number"
        min="0"
        max="100"
        step="any"
        aria-label={`Percentage of ${name}'s time for this team`}
        defaultValue={share}
        onKeyDown={(event) => event.key === "Enter" && event.currentTarget.blur()}
        onBlur={(event) => {
          const value = event.target.valueAsNumber;
          if (!event.target.validity.valid || Number.isNaN(value)) event.target.value = String(share);
          else if (value !== share) onSave(value);
        }}
      />{" "}
      %
    </span>
  );
}

function daysText({ start_date, end_date, is_half }: DaysOff): string {
  const days = start_date === end_date ? formatShortDate(start_date) : `${formatShortDate(start_date)} to ${formatShortDate(end_date)}`;
  return is_half ? `${days} (half)` : days;
}

/** The days off that fall between two days. */
function DaysOffText({ daysOff, from, to, none }: { daysOff: DaysOff[]; from: string; to: string; none: string }) {
  if (daysOff.length === 0) return none;
  return daysOff.map((entry) => (
    <span key={entry.id} className="days-off">
      {daysText({ ...entry, start_date: entry.start_date < from ? from : entry.start_date, end_date: entry.end_date > to ? to : entry.end_date })}
    </span>
  ));
}

function BalanceWords({ needed, available }: { needed: number; available: number }) {
  const gap = hours(Math.abs(available - needed));
  if (gap === hours(0)) return <span>{available > 0 ? "Full" : "No time"}</span>;
  return available < needed ? <strong className="over">{gap} too much</strong> : <span>{gap} free</span>;
}

/** A bar of the time someone has, filled by their work. Work that doesn't fit runs past the end in red. */
function Balance({ needed, available, longest }: { needed: number; available: number; longest: number }) {
  const width = (value: number) => ({ width: `${(value / longest) * 100}%` });
  return (
    <div className="balance">
      <div className="balance-bar" aria-hidden="true">
        <span className="time" style={width(available)} />
        <span className="fits" style={width(Math.min(needed, available))} />
        {needed > available && <span className="extra" style={{ ...width(needed - available), left: width(available).width }} />}
      </div>
      <BalanceWords needed={needed} available={available} />
    </div>
  );
}

function DaysOffDialog(props: { personId: number | "anyone"; daysOff: DaysOff[]; onChanged: () => Promise<void>; onClose: () => void }) {
  const { project, account } = useProject();
  const canPlan = useCanPlan();
  const people: Member[] = assignableTo(project).filter((person) => canPlan(person.id));
  const first = props.personId === "anyone" ? account.id : props.personId;
  const [chosenId, setChosenId] = useState(first);
  const person = people.find((option) => option.id === chosenId) ?? people[0];
  const upcoming = props.daysOff.filter((entry) => entry.user_id === person?.id && entry.end_date >= today());
  const [start, setStart] = useState("");

  return (
    <Dialog title="Days off" onClose={props.onClose}>
      {!person ? (
        <p className="muted">Only people in this project can have days off here.</p>
      ) : (
        <>
          {people.length > 1 ? (
            <Field label="Person">
              <select value={person.id} onChange={(event) => setChosenId(Number(event.target.value))}>
                {people.map((option) => (
                  <option key={option.id} value={option.id}>
                    {option.name}
                  </option>
                ))}
              </select>
            </Field>
          ) : (
            <p>{person.name}</p>
          )}
          <ul className="settings-list" aria-label={`Days off for ${person.name}`}>
            {upcoming.map((entry) => (
              <li key={entry.id}>
                <span className="grow">{daysText(entry)}</span>
                <ConfirmButton
                  label="Remove"
                  question={`Remove ${person.name}'s time off, ${daysText(entry)}?`}
                  onConfirm={async () => {
                    await api("DELETE", `/projects/${project.id}/days-off/${entry.id}`);
                    await props.onChanged();
                  }}
                />
              </li>
            ))}
          </ul>
          {upcoming.length === 0 && <p className="muted">No days off coming up.</p>}
          <Form
            submit="Add days off"
            clearAfter
            cancel="Close"
            onCancel={props.onClose}
            onSubmit={async (data) => {
              await api("POST", `/projects/${project.id}/days-off`, {
                user_id: person.id,
                start_date: textFrom(data, "start_date"),
                end_date: textFrom(data, "end_date") || textFrom(data, "start_date"),
                is_half: data.has("is_half"),
              });
              setStart("");
              await props.onChanged();
            }}
          >
            <div className="pair">
              <Field label="First day">
                <input name="start_date" type="date" required value={start} onChange={(event) => setStart(event.target.value)} />
              </Field>
              <Field label="Last day (if more than one)">
                <input name="end_date" type="date" min={start} />
              </Field>
            </div>
            <label className="check">
              <input name="is_half" type="checkbox" /> Only half of each day
            </label>
            <p className="muted">People in your projects can see when you're away, but viewers can't. There's no need to say why.</p>
          </Form>
        </>
      )}
    </Dialog>
  );
}
